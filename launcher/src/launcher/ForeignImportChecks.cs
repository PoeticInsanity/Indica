// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

namespace Coroq {
internal sealed partial class Shell {
    internal static void ForeignImportChecks(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("foreignImport: " + what); };
        const string Slots = @"7952987A\saves\0009000000000001\00000000-0000-0000-0000-00007952987a";
        DateTime past = DateTime.UtcNow.AddDays(-5), today = DateTime.UtcNow.AddHours(-2);
        bool still = Motion.Still;
        var probe = EngineRunningProbe;
        UiContext(); Motion.Still = true; EngineRunningProbe = () => false;
        try {
            int n = 0;
            foreach (string code in Locale.Codes) foreach (string scene in code == "en" ? new[]{ "keep","all","only","picked","behind" } : new[]{ "all","picked" }) {
                string place = Path.Combine(root,n++ + scene), other = Path.Combine(place,"Runner","data"), here = Path.Combine(place,"data"), home = Directory.CreateDirectory(Path.Combine(place,"home")).FullName, said = code + ", " + scene;
                double there = scene == "behind" ? 0.004 : 0.41;
                SaveChecks.Story(Path.Combine(other,Slots),"SARC0000","Theirs",12,1,past,there);
                if (scene == "keep" || scene == "all") SaveChecks.Story(Path.Combine(other,Slots),"SARC0015","Their other",3,2,past,there - 0.001);
                SaveChecks.Story(Path.Combine(here,Slots),"SARC0000","Mine",2,7,today,0.005);
                if (scene == "keep" || scene == "all") SaveChecks.Story(Path.Combine(here,Slots),"SARC0015","Mine before",1,5,past.AddHours(-3),0.4);
                var shell = new Shell(home,new Preferences { onboarded = true, language = code, data = here, cache = Path.Combine(place,"cache"), lastVersion = Product.Version, whatsNewSeen = Product.Version },false);
                try {
                    var source = ForeignSaves.Read(other,here);
                    shell.foreign = new List<ForeignSource> { source }; shell.foreignOurs = 1;
                    var lines = shell.ForeignLines().ToList();
                    if (scene == "behind") {
                        need(source.NewerHere == 1 && !source.Offered && lines.Count == 0 && shell.ForeignStrip() == null,said + ": an older save that is not further is offered");
                        continue;
                    }
                    need(source.Further && lines.Count == 1 && shell.ForeignStrip() != null,said + ": a game further on elsewhere is not offered, because one started here is newer");
                    var close = LogicalAll<Button>(lines[0]).SingleOrDefault(b => NameOf(b) == shell.T("close"));
                    need((close != null) == (scene == "only" || scene == "picked"),said + ": the way to close the offer");
                    if (scene == "picked") shell.ConfirmImport(Weighed(SaveFiles.Plan(new[]{ other },true,here),here),"Runner"); else shell.ImportForeign(source);
                    Func<string,Button> button = label => LogicalAll<Button>(shell.overlay).SingleOrDefault(b => NameOf(b) == label);
                    string keep = shell.T("foreignKeepNewer"), every = shell.T(scene == "picked" ? "saveReplace" : "foreignTakeAll");
                    PumpUntil(() => button(every) != null,8000,said + ": no question");
                    string asked = String.Join(" | ",LogicalTexts(shell.overlay));
                    need(asked.Contains(shell.T("foreignNewerOne")) && asked.Contains((41.0).ToString("0.0",shell.locale.Culture)) && asked.Contains((0.5).ToString("0.0",shell.locale.Culture)) && !asked.Contains("{"),said + ": the newer save here and the one that goes further elsewhere: " + asked);
                    need(scene != "picked" || asked.Contains(shell.T("saveReplaceOne","Mine")),said + ": the question names the save here: " + asked);
                    need((button(keep) == null) == (scene == "only" || scene == "picked"),said + ": the choice to keep the newer save");
                    button(scene == "keep" ? keep : every).RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                    PumpUntil(() => !shell.working && Archives.History(shell.history).Count > 0,20000,said + ": not imported");
                    var got = SaveFiles.List(here).OrderBy(s => s.Name,StringComparer.Ordinal).Select(s => s.Caption).ToArray();
                    need(got.SequenceEqual(scene == "keep" ? new[]{ "Mine","Their other" } : scene == "all" ? new[]{ "Theirs","Their other" } : new[]{ "Theirs" }),said + ": " + String.Join(", ",got));
                    var copy = Archives.History(shell.history).Single();
                    need(copy.Info.reason == "beforeImport" && copy.Info.files.Any(f => f.path.Contains("SARC0000~")),said + ": the saves here copied first");
                } finally { shell.Close(); }
            }
            foreach (string code in Locale.Codes) {
                string place = Path.Combine(root,"empty-" + code), here = Directory.CreateDirectory(Path.Combine(place,"data")).FullName, home = Directory.CreateDirectory(Path.Combine(place,"home")).FullName;
                var shell = new Shell(home,new Preferences { onboarded = true, language = code, data = here, cache = Path.Combine(place,"cache"), lastVersion = Product.Version, whatsNewSeen = Product.Version },false);
                try {
                    Func<bool> said = () => {
                        shell.SaveFilesPane(new StackPanel());
                        var part = shell.saveFilesElsewhere;
                        need(LogicalTexts(part).Contains(shell.T("saveFilesElsewhere")) && LogicalAll<Button>(part).Single().Content != null && NameOf(LogicalAll<Button>(part).Single()) == shell.T("chooseFolder"),code + ": a sentence and the button to choose the folder");
                        return part.Visibility == Visibility.Visible;
                    };
                    shell.foreign = null; need(!said(),code + ": nothing is said before the search is over");
                    shell.foreign = new List<ForeignSource>(); need(said(),code + ": the search found nothing, and the pane does not say so");
                    shell.foreign.Add(new ForeignSource { Name = "Runner", Data = Path.Combine(place,"Runner","data"), Install = Path.Combine(place,"Runner"), Slots = 1, Fresh = 1 }); need(!said(),code + ": saves are offered, and the pane says that there are none");
                    shell.foreign.Clear(); SaveChecks.Story(Path.Combine(here,Slots),"SARC0000","Mine",2,7,today,0.005); need(!said(),code + ": a save here, and the pane asks for a folder");
                } finally { shell.Close(); }
            }
        } finally { Motion.Still = still; EngineRunningProbe = probe; }
        Console.WriteLine("foreignImport: a game further on elsewhere is offered even when one started here is newer; the player keeps the newer saves or takes them all, with both sides said, in " + Locale.Codes.Length + " languages");
    }
    static void ForeignSearchChecks(string root,string slots,DateTime past,Action<bool,string> need) {
        string desk = Directory.CreateDirectory(Path.Combine(root,"Desk")).FullName, first = Path.Combine(desk,"First","data"), second = Path.Combine(desk,"Second","data"), away = Path.Combine(root,"Away");
        int walks = 0;
        var probe = ForeignSaves.PlacesProbe;
        ForeignSaves.PlacesProbe = games => { System.Threading.Interlocked.Increment(ref walks); return games.Any() ? new List<string> { desk } : new List<string>(); };
        Func<string,bool,Shell> start = (name,added) => {
            string home = Directory.CreateDirectory(Path.Combine(root,name)).FullName;
            var p = File.Exists(Path.Combine(home,"settings")) ? Preferences.Load(home)
                : new Preferences { onboarded = true, language = "en", data = Path.Combine(root,name + "-data"), cache = Path.Combine(root,name + "-cache"), lastVersion = Product.Version, whatsNewSeen = Product.Version };
            p.library = new List<GameEntry>();
            if (added) p.library.Add(new GameEntry { path = @"C:\Games\Stand-in\title.exe", title = "Stand-in" });
            var shell = new Shell(home,p,false);
            if (added) { shell.current = p.library[0]; shell.page = "details"; shell.detailsTab = "overview"; }
            shell.RenderPage(false);
            shell.ForeignAtStart();
            return shell;
        };
        Func<string,Shell> open = name => start(name,true);
        Action<Shell> saves = shell => { shell.detailsTab = "saves"; shell.RenderPage(false); };
        Action<Shell,string,int,string> says = (shell,what,walked,offered) => {
            PumpUntil(() => !shell.foreignLooking,20000,"foreignImport: " + what + ": the search does not end");
            shell.SettingsSaved.GetAwaiter().GetResult();
            string found = String.Join(" ",new[]{ "First","Second" }.SelectMany(name => LogicalTexts(shell.stage).Where(t => t != null && t.StartsWith(Tied(shell.T("foreignFound",name,"")),StringComparison.Ordinal)).Select(t => name)));
            need(walks == walked && found == offered,what + ": " + walks + " searches, offered: " + found);
        };
        Func<string,string> kept = name => { var folders = Preferences.Load(Path.Combine(root,name)).foreignFolders; return folders == null ? "never" : String.Join(" ",folders.OrderBy(f => f,StringComparer.Ordinal).Select(f => Path.GetFileName(Path.GetDirectoryName(f)))); };
        try {
            SaveChecks.Story(Path.Combine(first,slots),"SARC0000","Theirs",12,1,past,0.41);
            var shell = open("player");
            try { says(shell,"the first start",1,"First"); need(kept("player") == "First","what the first start found is kept: " + kept("player")); } finally { shell.Close(); }
            SaveChecks.Story(Path.Combine(second,slots),"SARC0000","Others",12,1,past.AddDays(-1),0.39);
            shell = open("player");
            try {
                says(shell,"the second start offers what was found, without a search",1,"First");
                saves(shell); says(shell,"the saves opened",2,"First Second");
                saves(shell); says(shell,"the saves drawn again",2,"First Second");
                need(kept("player") == "First Second","what the second search found is kept: " + kept("player"));
            } finally { shell.Close(); }
            shell = open("player");
            try { saves(shell); says(shell,"the saves opened while the start looks at what was found",3,"First Second"); } finally { shell.Close(); }
            Directory.Move(Path.GetDirectoryName(first),away);
            shell = open("player");
            try { says(shell,"a folder that is no longer there",3,"Second"); saves(shell); says(shell,"a folder that is no longer there, the saves opened",4,"Second"); } finally { shell.Close(); }
            Directory.Move(away,Path.GetDirectoryName(first));
            shell = open("player");
            try { says(shell,"the folder is back",4,"First"); need(shell.foreign.Count == 2,"the folder is back: " + shell.foreign.Count); } finally { shell.Close(); }
            Directory.Move(second,away); Directory.CreateDirectory(second);
            shell = open("player");
            try { says(shell,"a folder that cannot be read for now",4,"First"); saves(shell); says(shell,"a folder that cannot be read for now, the saves opened",5,"First"); need(kept("player") == "First Second","it is not forgotten: " + kept("player")); } finally { shell.Close(); }
            Directory.Delete(second); Directory.Move(away,second);
            shell = open("player");
            try { says(shell,"the folder can be read again",5,"First"); need(shell.foreign.Count == 2,"the folder can be read again: " + shell.foreign.Count); } finally { shell.Close(); }
            foreach (int walked in new[]{ 6,7 }) {
                shell = start("newcomer",false);
                try { says(shell,"a start before any game is added",walked,""); need(kept("newcomer") == "never","a search without a game is not the last one: " + kept("newcomer")); } finally { shell.Close(); }
            }
            shell = start("newcomer",true);
            try { says(shell,"the first start with a game, the saves beside it",8,"First"); need(kept("newcomer") == "First Second","what it found is kept: " + kept("newcomer")); } finally { shell.Close(); }
            Directory.Move(desk,away); Directory.CreateDirectory(desk);
            shell = open("nobody");
            try { says(shell,"nothing on the PC",9,""); need(kept("nobody") == "","a search that found nothing is kept: " + kept("nobody")); } finally { shell.Close(); }
            shell = open("nobody");
            try { need(!shell.foreignLooking && shell.foreign == null,"a start that knows of nothing looks for nothing"); saves(shell); says(shell,"nothing on the PC, the saves opened",10,""); need(shell.NoneElsewhere,"the saves say that there is nothing elsewhere"); } finally { shell.Close(); }
        } finally { ForeignSaves.PlacesProbe = probe; }
    }
}
}
