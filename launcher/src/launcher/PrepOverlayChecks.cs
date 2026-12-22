// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    static void CheckPrepOverlay(bool condition,string detail) {
        if (!condition) throw new InvalidOperationException("prepOverlay: " + detail);
    }

    internal static void PrepOverlayChecks(string home) {
        string saved = Environment.GetEnvironmentVariable(PrepOverlay.Variable);
        try {
            Environment.SetEnvironmentVariable(PrepOverlay.Variable,null);
            string folder = Path.Combine(home,"overlay");
            CheckPrepOverlay(PrepOverlay.Read(folder) == 0,"default badge");
            const string tail = "shader_badge = false\nfuture = 9\n[window]\nprep_overlay = \"fullscreen\"\n";
            string path = OverlayKey.PathIn(folder);
            Files.WriteAtomic(path,"[overlay]\n" + tail);
            CheckPrepOverlay(PrepOverlay.Read(folder) == 0,"other section");
            foreach (string value in new[]{"\"pause\"","\"Fullscreen\"","fullscreen","\"fullscreen","0",""}) {
                OverlayKey.SetField(folder,PrepOverlay.Field,value);
                CheckPrepOverlay(PrepOverlay.Read(folder) == 0,"invalid mode");
            }
            foreach (int i in new[]{1,0}) {
                OverlayKey.SetField(folder,PrepOverlay.Field,PrepOverlay.Value(i));
                string expected = i == 1 ? "\"fullscreen\"" : "\"badge\"";
                CheckPrepOverlay(PrepOverlay.Read(folder) == i,"round trip");
                CheckPrepOverlay(File.ReadAllText(path) == "[overlay]\nprep_overlay = " + expected + "\n" + tail,"profile");
            }
            Console.WriteLine("prep-file " + Convert.ToBase64String(File.ReadAllBytes(path)));
            bool refused = false;
            try { PrepOverlay.Value(2); } catch (ArgumentOutOfRangeException) { refused = true; }
            CheckPrepOverlay(refused,"invalid index");
            UiContext();
            Motion.Still = true;
            foreach (string code in Locale.Codes) {
                var menu = GameMenu.Texts(code);
                foreach (string key in new[]{"panel.prep_overlay","panel.prep_overlay.badge","panel.prep_overlay.fullscreen","panel.help.prep_overlay"})
                    CheckPrepOverlay(menu.ContainsKey(key) && !String.IsNullOrWhiteSpace(menu[key]),key + " in " + code);
                var shell = SettingsWindow(home,code);
                Action<string,int,bool> stands = (mode,choice,locked) => {
                    Environment.SetEnvironmentVariable(PrepOverlay.Variable,mode);
                    var row = shell.RowDrawn("overlay.prep_overlay").Now;
                    CheckPrepOverlay(row.Label == menu["panel.prep_overlay"] && row.Labels.SequenceEqual(new[]{menu["panel.prep_overlay.badge"],menu["panel.prep_overlay.fullscreen"]}) && row.At == choice,"choice " + code);
                    CheckPrepOverlay(row.Free != locked && (row.Lock ?? "").Contains(PrepOverlay.Variable) == locked,"lock " + code);
                };
                stands(null,0,false);
                shell.RowChoose("overlay.prep_overlay",1);
                stands("badge",0,true);
                stands("pause",1,false);
                shell.RowChoose("overlay.prep_overlay",0);
                stands(" fullscreen ",1,true);
                stands(null,0,false);
            }
            Console.WriteLine("prepOverlay OK");
        } finally { Environment.SetEnvironmentVariable(PrepOverlay.Variable,saved); }
    }
}
}
