// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class PcKeysChecks {
    const string Shared = "Menu=Esc,P DpadUp=Up DpadDown=Down DpadLeft=Left,WheelUp DpadRight=Right,WheelDown", Look = "LookUp=I LookDown=K LookLeft=J LookRight=L",
        Walks = "MoveUp=W MoveDown=S MoveLeft=A MoveRight=D", Drives = "MoveUp=LShift,RShift MoveDown=LCtrl,RCtrl MoveLeft=A MoveRight=D",
        Flies = "MoveUp=LShift,Numpad8 MoveDown=LCtrl,Numpad5 MoveLeft=Q,Numpad4 MoveRight=E,Numpad6";
    static readonly string nl = ((char)10).ToString();

    internal static void Need(bool ok,string what) {
        if (!ok) throw new InvalidOperationException("pcKeys: " + what);
    }
    static int At(string action) { return Array.IndexOf(GameMenu.Actions,action); }
    static bool Pair(int[] keys,int first,int second) { return keys[0] == first && keys[1] == second; }
    static bool Same(int[][] a,int[][] b) { return KeyContextChecks.Same(a,b); }
    static string Listed(int[][] keys) {
        return String.Join(" ",keys.Select((pair,a) => GameMenu.Actions[a] + "=" + String.Join(",",pair.Where(k => k != 0).Select(GameMenu.KeyName))));
    }

    internal static void Run(string root,string home,Preferences p) {
        var keyboard = GameMenu.KeyOnThisKeyboard;
        try {
            GameMenu.KeyOnThisKeyboard = scan => 0;
            Tables();
            Marker();
            Unknown();
            Picked();
            SharedFiles();
            Uses();
        } finally { GameMenu.KeyOnThisKeyboard = keyboard; }
        Console.WriteLine("pcKeys: PC standard and its marker as the engine reads them, the two older layouts unmoved, a layout taken and left; what each button does, by situation");
    }

    static void Tables() {
        string foot = "A=Enter,Space B=Backspace,LCtrl X=R Y=F LB=Tab,Mouse4 RB=Q,Mouse5 LT=Mouse2 RT=Mouse1 LS=LShift RS=C,Mouse3 View=V " + Shared + " " + Walks + " " + Look;
        string air = "A=Enter B=Backspace X=R Y=F LB=Mouse2,Tab RB=Mouse1,Space LT=S RT=W LS=G RS=C,Mouse3 View=V " + Shared + " " + Flies + " " + Look;
        string menus = foot.Replace("LB=Tab,Mouse4 RB=Q,Mouse5","LB=Q,Tab RB=E,Mouse5");
        foreach (var given in new[]{KeyBase.Action,KeyBase.Unknown})
            foreach (var known in new Dictionary<int,string> { {0,foot},{3,air},{4,foot},{5,menus} })
                Need(Listed(GameMenu.ContextDefaults(known.Key,given)) == known.Value,given + ", " + GameMenu.Contexts[known.Key] + ": the keys of the last versions: " + Listed(GameMenu.ContextDefaults(known.Key,given)));
        Need(Listed(GameMenu.ClassicKeys()) == "A=Enter B=Backspace X=X Y=Y LB=Q RB=E LT=Z RT=C LS=F RS=H View=Tab Menu=Esc DpadUp=Up DpadDown=Down DpadLeft=Left DpadRight=Right " + Walks + " " + Look,"Classic: the keys of the last versions");

        string pcFoot = "A=Space,Enter B=LCtrl,Backspace X=R Y=F,E LB=Tab,Mouse4 RB=Q,Mouse5 LT=Mouse2 RT=Mouse1 LS=LShift RS=C,Mouse3 View=M,V " + Shared + " " + Walks + " " + Look;
        string pcMenus = "A=Enter,Space B=Backspace,LCtrl X=R Y=F LB=Q,Tab RB=E,Mouse5 LT=Mouse2 RT=Mouse1 LS=LShift RS=C,Mouse3 View=M,V " + Shared + " " + Walks + " " + Look;
        foreach (var known in new Dictionary<int,string> { {0,pcFoot},{3,air.Replace("View=V","View=M,V")},{4,pcFoot},{5,pcMenus} })
            Need(Listed(GameMenu.ContextDefaults(known.Key,KeyBase.Pc)) == known.Value,"PC standard, " + GameMenu.Contexts[known.Key] + ": " + Listed(GameMenu.ContextDefaults(known.Key,KeyBase.Pc)));
        foreach (int context in new[]{1,2}) {
            int[][] was = GameMenu.ContextDefaults(context), now = GameMenu.ContextDefaults(context,KeyBase.Pc);
            Need(Pair(was[At("LS")],'G',0xA0) && Pair(was[At("View")],'V',0) && Pair(now[At("LS")],'E','G') && Pair(now[At("View")],'M','V')
                && Enumerable.Range(0,was.Length).All(a => a == At("LS") || a == At("View") || Pair(now[a],was[a][0],was[a][1])),GameMenu.Contexts[context] + ": the horn and the map alone differ");
        }

        var azerty = new Dictionary<int,int> { {0x10,'A'},{0x11,'Z'},{0x1E,'Q'},{0x2C,'W'} }; var qwertz = new Dictionary<int,int> { {0x15,'Z'},{0x2C,'Y'} };
        foreach (var letters in new[]{new Dictionary<int,int>(),azerty,qwertz}) {
            GameMenu.KeyOnThisKeyboard = scan => { int vk; return letters.TryGetValue(scan,out vk) ? vk : 0; };
            for (int c = 0; c < GameMenu.Contexts.Length; c++) {
                var held = GameMenu.ContextDefaults(c,KeyBase.Pc).SelectMany(pair => pair).Where(k => k != 0).ToList();
                Need(held.Distinct().Count() == held.Count,GameMenu.Contexts[c] + ": no key for two buttons (" + letters.Count + " letters moved)");
            }
        }
        GameMenu.KeyOnThisKeyboard = scan => 0;
    }

    static void Marker() {
        foreach (string text in new[]{null,"","[overlay]" + nl,"[mouse]" + nl + "enabled = true" + nl,"[keys]" + nl,"[keys]" + nl + "A = \"T\"" + nl,"[keys.vehicle]" + nl + "layout = \"pc\"" + nl}) {
            int[][] wantContext = GameMenu.IndicaBaseline(text) ? GameMenu.IndicaContext(1) : GameMenu.ContextDefaults(1);
            Need(GameMenu.BaseOf(text) == KeyBase.Action && Pair(GameMenu.ReadKeys(text)[At("View")],'V',0) && Same(GameMenu.ReadContextKeys(text,1),wantContext),"no marker: the keys of the last versions: " + text);
            string again = GameMenu.WithKeys(text,GameMenu.ReadKeys(text));
            Need(GameMenu.BaseOf(again) == KeyBase.Action && !again.Contains(GameMenu.BaseComment),"no marker: none written: " + again);
        }
        string fresh = GameMenu.KeysText(GameMenu.DefaultKeys(KeyBase.Pc),KeyBase.Pc);
        Need(fresh == "[keys]" + nl + "# The keyboard's stand-in pad (the title sees it while no pad is connected):" + nl
            + "# action = \"key, key\" (two keys at most). An action not listed has its default keys." + nl + GameMenu.BaseComment + nl + "layout = \"pc\"" + nl,"the marker alone, written as the engine writes it");
        foreach (string text in new[]{fresh,"[keys]" + nl + "layout = \"pc\"" + nl + "x = \"T\"" + nl + "[keys.boat]" + nl + "LS = \"Z\"" + nl,
            "[keys.boat]" + nl + "LS = \"Z\"" + nl + "[keys]" + nl + "X = \"T\"" + nl + "Layout = PC # mine" + nl,"[keys]" + nl + "layout = \"action\"" + nl + "layout = \"pc\"" + nl + "X = \"T\"" + nl + "[keys.boat]" + nl + "LS = \"Z\"" + nl}) {
            int[][] foot = GameMenu.DefaultKeys(KeyBase.Pc), boat = GameMenu.ContextDefaults(2,KeyBase.Pc);
            if (text != fresh) { foot[At("X")] = new[]{(int)'T',0}; boat[At("LS")] = new[]{(int)'Z',0}; }
            Need(GameMenu.BaseOf(text) == KeyBase.Pc && Same(GameMenu.ReadKeys(text),foot) && Same(GameMenu.ReadContextKeys(text,2),boat)
                && Same(GameMenu.ReadContextKeys(text,1),GameMenu.ContextDefaults(1,KeyBase.Pc)),"the marker read wherever it stands: " + text);
            string written = GameMenu.WithContextKeys(GameMenu.WithKeys(text,foot),boat,2);
            Need(written.Split((char)10).Count(l => l.Split('#')[0].Trim().StartsWith("layout",StringComparison.OrdinalIgnoreCase)) == 1 && GameMenu.BaseOf(written) == KeyBase.Pc
                && Same(GameMenu.ReadKeys(written),foot) && Same(GameMenu.ReadContextKeys(written,2),boat) && !written.Contains("View"),"the marker kept by a key given, the defaults not written: " + written);
        }
        Need(GameMenu.BaseOf("[keys]" + nl + "layout = \"action\"" + nl) == KeyBase.Action,"the other word");
    }

    static void Unknown() {
        foreach (string word in new[]{"\"mmo\"","\"\"","2"}) {
            string text = "[keys]" + nl + "layout = " + word + nl + "X = \"T\"" + nl;
            Need(GameMenu.BaseOf(text) == KeyBase.Unknown && Pair(GameMenu.ReadKeys(text)[At("A")],0x0D,0x20) && GameMenu.LayoutOf(GameMenu.ReadKeys(text),KeyBase.Unknown) == -1,"a marker of another version: Action game's keys, and no layout claimed");
            Need(GameMenu.WithKeys(text,GameMenu.ReadKeys(text)).Contains("layout = " + word + nl),"it stays in the file: " + word);
            foreach (int layout in new[]{0,1,2}) {
                string picked = GameMenu.WithLayout(text,layout);
                Need(!picked.Contains("layout = " + word) && GameMenu.LayoutOf(GameMenu.ReadKeys(picked),GameMenu.BaseOf(picked)) == layout,"until a layout is picked: " + layout);
            }
        }
    }

    static void Picked() {
        string mine = "[mouse]" + nl + "enabled = false" + nl + "[keys]" + nl + "X = \"T\"" + nl + "[keys.vehicle]" + nl + "X = \"E\"" + nl + "[keys.boat]" + nl + "LS = \"T\"" + nl
            + "[keys.aircraft]" + nl + "RollLeft = \"M\"" + nl;
        string there = GameMenu.WithLayout(mine,2);
        int[][] car = GameMenu.ReadContextKeys(there,1), boat = GameMenu.ReadContextKeys(there,2), plane = GameMenu.ReadContextKeys(there,3);
        Need(Same(GameMenu.ReadKeys(there),GameMenu.DefaultKeys(KeyBase.Pc)) && GameMenu.SectionField(there,"mouse","enabled") == "true","PC standard picked: its keys on foot, the mouse on");
        Need(Pair(car[At("X")],'E',0) && Pair(car[At("LS")],'G',0) && Pair(car[At("View")],'M','V') && Pair(boat[At("LS")],'T',0) && Pair(boat[At("View")],'M','V')
            && Pair(plane[At("View")],'V',0) && GameMenu.ReadExtraKeys(there,3,"RollLeft")[0] == 'M',"the player's keys elsewhere kept, and theirs alone: " + there);
        Need(Same(GameMenu.ReadContextKeys(there,4),GameMenu.ContextDefaults(4,KeyBase.Pc)) && Same(GameMenu.ReadContextKeys(there,5),GameMenu.ContextDefaults(5,KeyBase.Pc)),"the situations never changed follow");
        foreach (int layout in new[]{0,1}) {
            string back = GameMenu.WithLayout(there,layout);
            Need(GameMenu.BaseOf(back) == KeyBase.Action && !back.Contains(GameMenu.BaseField) && GameMenu.LayoutOf(GameMenu.ReadKeys(back)) == layout
                && Enumerable.Range(1,5).All(c => Same(GameMenu.ReadContextKeys(back,c),GameMenu.ReadContextKeys(mine,c))),"left again: every situation as it was: " + back);
        }
        Need(Same(GameMenu.ReadContextKeys(GameMenu.WithLayout(mine,1),1),GameMenu.ReadContextKeys(mine,1)) && GameMenu.WithLayout(mine,0).Contains("[keys.vehicle]" + nl + "X = \"E\""),"between the two older layouts: the other sections untouched");
    }

    static void SharedFiles() {
        string mine = GameMenu.KeysText(GameMenu.DefaultKeys(KeyBase.Pc),KeyBase.Pc), older = "[keys]" + nl + "X = \"G\"" + nl;
        string file = GameMenu.ExportKeys(mine,"1.6.0");
        Need(GameMenu.KeysFile(file) && GameMenu.SharedEntries(file) == 1 && GameMenu.BaseOf(GameMenu.WithSharedKeys(older,file)) == KeyBase.Pc
            && Same(GameMenu.ReadKeys(GameMenu.WithSharedKeys(older,file)),GameMenu.DefaultKeys(KeyBase.Pc)),"exported and imported with its marker");
        string from = GameMenu.WithSharedKeys(mine,GameMenu.ExportKeys(older,"1.5.1"));
        Need(GameMenu.BaseOf(from) == KeyBase.Action && Same(GameMenu.ReadKeys(from),GameMenu.ReadKeys(older)),"an older version's file: the keys its player had");
    }

    static void Uses() {
        var said = Enumerable.Range(0,GameMenu.Contexts.Length).SelectMany(c => GameMenu.Actions.Select(a => GameMenu.KeyUse(c,a))).Distinct().ToList();
        Need(said.Count == 39,"what the buttons do, " + said.Count + " lines");
        foreach (string code in Locale.Codes)
            foreach (string use in said)
                Need(!String.IsNullOrWhiteSpace(GameMenu.Text(code,use)) && (code == "en" || GameMenu.Text(code,use) != GameMenu.Text("en",use)),code + ": " + use);
        Need(GameMenu.KeyUse(0,"A") == "bind.use.jump" && GameMenu.KeyUse(0,"X") == "bind.use.reload" && GameMenu.KeyUse(1,"X") == "bind.use.melee"
            && GameMenu.KeyUse(2,"A") == "bind.use.handbrake" && GameMenu.KeyUse(5,"DpadLeft") == "bind.use.select"
            && GameMenu.KeyUse(0,"DpadLeft") == "bind.use.other" && GameMenu.KeyUse(4,"RT") == "bind.use.other","the button's line in its situation");
    }
}
}
