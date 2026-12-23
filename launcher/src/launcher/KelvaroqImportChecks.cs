// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Windows.Controls;

namespace Coroq {
internal static class KelvaroqImportChecks {
    const string Suite = "kelvaroqImport", Saves = @"data\7952987A\saves\0009000000000001\00000000-0000-0000-0000-00007952987a\", SaveFolder = Saves + "SAVE_1~00ff", Slot = SaveFolder + @"\v57\0", Theirs = "{\"schema_version\":2,\"library\":[{\"title\":\"theirs\"}]}",
        Empty = "{\"schema_version\":2,\"library\":[]}", Used = "{\"schema_version\":2,\"library\":[{\"title\":\"ours\"}]}";
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException(Suite + ": " + what); }
    static void Put(string path,string text) { Directory.CreateDirectory(Path.GetDirectoryName(path)); File.WriteAllText(path,text); }

    sealed class Pc {
        internal readonly string Roaming, Local;
        internal string From { get { return Path.Combine(Roaming,KelvaroqImport.Tool); } }
        internal string FromLocal { get { return Path.Combine(Local,KelvaroqImport.Tool); } }
        internal string To { get { return Path.Combine(Roaming,"Coroq"); } }
        internal string ToLocal { get { return Path.Combine(Local,"Coroq"); } }
        internal Pc(string root) {
            Roaming = Path.Combine(root,"Roaming"); Local = Path.Combine(root,"Local");
            Put(Path.Combine(From,"settings"),Theirs);
            Put(Path.Combine(From,"graphics.json"),"{\"format\":\"kelvaroq-graphics\",\"language\":\"fr\"}");
            Put(Path.Combine(From,"history","a.zip"),"archive");
            Put(Path.Combine(FromLocal,Slot),new string('s',900000));
            Put(Path.Combine(Path.GetDirectoryName(Path.Combine(FromLocal,Slot)),"manifest"),"names");
            Put(Path.Combine(FromLocal,"data","7952987A","storage","settings","s"),"theirs");
        }
        internal void Run(Action<long,long> progress = null,int wait = 0) {
            KelvaroqImport.Imported = KelvaroqImport.Library = KelvaroqImport.Elsewhere = KelvaroqImport.Stopped = false; KelvaroqImport.SavesKept = 0; KelvaroqImport.Trouble = null; KelvaroqImport.Said.Clear();
            KelvaroqImport.Run(Roaming,Local,progress,wait);
        }
        internal bool Whole {
            get {
                return File.ReadAllText(Path.Combine(To,"settings")) == Theirs && File.ReadAllText(Path.Combine(To,"history","a.zip")) == "archive"
                    && File.ReadAllText(Path.Combine(To,"graphics.json")).Contains("coroq-graphics") && File.ReadAllText(Path.Combine(ToLocal,Slot)) == File.ReadAllText(Path.Combine(FromLocal,Slot))
                    && File.Exists(Path.Combine(To,KelvaroqImport.Marker)) && File.Exists(Path.Combine(ToLocal,KelvaroqImport.Marker)) && !Staged;
            }
        }
        internal bool Staged { get { return Directory.Exists(Path.Combine(To,KelvaroqImport.StageName)) || Directory.Exists(Path.Combine(ToLocal,KelvaroqImport.StageName)); } }
        internal bool Untouched { get { return !Directory.Exists(To) && !Directory.Exists(ToLocal); } }
        internal string Heard { get { return String.Join(" | ",KelvaroqImport.Said) + " " + (KelvaroqImport.Trouble == null ? "" : KelvaroqImport.Trouble.Message + " " + String.Join(",",KelvaroqImport.Trouble.Args)); } }
    }
    sealed class Cut : Exception {}

    internal static void Run(string root) {
        var free = KelvaroqImport.FreeSpace;
        var playing = KelvaroqImport.Playing;
        try {
            KelvaroqImport.Playing = () => false;
            Cuts(Path.Combine(root,"cut"));
            Waiting(Path.Combine(root,"open"));
            Kept(Path.Combine(root,"kept"));
            Beside(Path.Combine(root,"beside"));
            Unread(Path.Combine(root,"unread"));
            Room(Path.Combine(root,"room"));
            Linked(Path.Combine(root,"linked"));
            Together(Path.Combine(root,"together"));
            Shown();
            foreach (string code in Locale.Codes) {
                var words = new Locale(code);
                Need(new[]{ new Problem("kelvaroqImportOpen"),new Problem("kelvaroqImportPartly",3,"a.json"),new Problem("kelvaroqImportNoRoom","C:",900,100),new Problem("kelvaroqImportFailed","x") }
                    .All(p => words.Error(p).Length > 20 && !words.Error(p).Contains("{")),code + ": what the import says");
            }
        } finally {
            KelvaroqImport.FreeSpace = free; KelvaroqImport.Playing = playing; KelvaroqImport.Step = null;
            KelvaroqImport.Imported = KelvaroqImport.Library = KelvaroqImport.Elsewhere = KelvaroqImport.Stopped = false; KelvaroqImport.SavesKept = 0; KelvaroqImport.Trouble = null; KelvaroqImport.Said.Clear();
        }
    }

    static void Cuts(string root) {
        int cuts = 0;
        for (; ; cuts++) {
            var pc = new Pc(Path.Combine(root,cuts.ToString()));
            int left = cuts;
            bool cut = false;
            KelvaroqImport.Step = () => { if (left-- == 0) { cut = true; throw new Cut(); } };
            try { pc.Run(); } catch (Cut) {}
            KelvaroqImport.Step = null;
            if (!cut) { Need(pc.Whole && KelvaroqImport.Library && KelvaroqImport.Trouble == null,"a copy without a cut: " + pc.Heard); break; }
            string save = Path.Combine(pc.ToLocal,Slot);
            Need(!File.Exists(save) || new FileInfo(save).Length == 900000,"cut " + cuts + ": a save cut short under its own name");
            Need(!File.Exists(Path.Combine(pc.To,KelvaroqImport.Marker)),"cut " + cuts + ": taken for finished");
            if (!File.Exists(Path.Combine(pc.ToLocal,KelvaroqImport.Marker))) Put(Path.Combine(pc.ToLocal,KelvaroqImport.StageName,"next","v57","0"),"torn");
            Put(Path.Combine(pc.To,KelvaroqImport.StageName,"next"),"torn");
            pc.Run();
            Need(pc.Whole,"cut " + cuts + ": not finished at the next start: " + pc.Heard);
        }
        Need(cuts > 6,"only " + cuts + " cuts");
        var stopped = new Pc(Path.Combine(root,"stopped"));
        long last = -1, all = 0;
        stopped.Run((done,total) => { Need(done >= last && done <= total && total > 900000,"the progress goes back or over"); last = done; all = total; if (done > 300000) KelvaroqImport.Stopped = true; });
        Need(KelvaroqImport.Stopped && last < all && !File.Exists(Path.Combine(stopped.To,KelvaroqImport.Marker)),"the player's stop: " + stopped.Heard);
        stopped.Run();
        Need(stopped.Whole,"the import after the player's stop: " + stopped.Heard);
        Console.WriteLine(Suite + ": cut before each of its " + cuts + " blocks or stopped by the player, no save under its name until it is whole, finished at the next start");
    }

    static void Waiting(string root) {
        foreach (string where in new[]{ "Roaming","Local" }) {
            var pc = new Pc(Path.Combine(root,where));
            string held = where == "Roaming" ? Path.Combine(pc.From,"session.lock") : Path.Combine(pc.FromLocal,"settings","session.lock");
            Directory.CreateDirectory(Path.GetDirectoryName(held));
            using (new FileStream(held,FileMode.Create,FileAccess.ReadWrite,FileShare.None)) pc.Run();
            Need(pc.Untouched && !KelvaroqImport.Imported && KelvaroqImport.Trouble.Message == "kelvaroqImportOpen" && KelvaroqImport.Said.Count == 1,"Kelvaroq open (" + where + "): " + pc.Heard);
            Put(Path.Combine(pc.To,"settings"),Empty); Put(Path.Combine(pc.To,"graphics.json"),"{\"format\":\"coroq-graphics\"}");
            pc.Run();
            Need(pc.Whole && KelvaroqImport.Library && File.ReadAllText(Path.Combine(pc.To,"settings" + KelvaroqImport.AsideName)) == Empty,"the import once Kelvaroq is closed, Coroq opened in between: " + pc.Heard);
        }
        var game = new Pc(Path.Combine(root,"playing"));
        KelvaroqImport.Playing = () => true;
        game.Run();
        KelvaroqImport.Playing = () => false;
        Need(game.Untouched && KelvaroqImport.Trouble.Message == "kelvaroqImportOpen","a game of Kelvaroq running: " + game.Heard);
        Console.WriteLine(Suite + ": nothing copied from either folder while Kelvaroq or its game runs; the library comes at the next start even when Coroq was opened in between");
    }

    static void Kept(string root) {
        var pc = new Pc(root);
        Put(Path.Combine(pc.To,"settings"),Used);
        string own = Path.Combine(pc.ToLocal,SaveFolder,"v3","0");
        Put(own,"played in Coroq");
        Put(Path.Combine(pc.FromLocal,Saves + @"SAVE_2~00ee\v4\0"),"second");
        pc.Run();
        Need(File.ReadAllText(own) == "played in Coroq" && Directory.GetDirectories(Path.Combine(pc.ToLocal,SaveFolder)).Length == 1,"a version of Kelvaroq's put beside the save played in Coroq");
        string second = Path.Combine(pc.ToLocal,Saves + @"SAVE_2~00ee\v4\0");
        Need(File.Exists(second) && File.ReadAllText(second) == "second","a save Coroq does not have left out, because it has another one: " + pc.Heard);
        Need(File.ReadAllText(Path.Combine(pc.To,"settings")) == Used && KelvaroqImport.Imported && !KelvaroqImport.Library,"the library of Coroq replaced: " + pc.Heard);
        Console.WriteLine(Suite + ": a save already played in Coroq keeps its folder to itself, its library too");
    }

    static void Beside(string root) {
        var pc = new Pc(root);
        string theirs = Path.Combine(pc.FromLocal,Saves), ours = Path.Combine(pc.ToLocal,Saves);
        foreach (string name in new[]{ "SARC0000","SARC0001","SARC0002","SARC0015" }) SaveChecks.Save(theirs,name,"In Kelvaroq",57,4096,1);
        foreach (string name in new[]{ "SARC0000","SARC0001" }) SaveChecks.Save(ours,name,"In Coroq",3,4096,7);
        SaveChecks.Save(ours,"SARC0002","In Kelvaroq",2,4096,1);
        pc.Run();
        var here = SaveFiles.List(Path.Combine(pc.ToLocal,"data")).Where(s => !s.Damaged).OrderBy(s => s.Name,StringComparer.Ordinal).Select(s => s.Name + " " + s.Caption).ToArray();
        Need(here.SequenceEqual(new[]{ "SARC0000 In Coroq","SARC0001 In Coroq","SARC0002 In Kelvaroq","SARC0015 In Kelvaroq" }),"saves beside saves: " + String.Join(", ",here));
        Need(KelvaroqImport.SavesKept == 2,"saves of the same name and not the same, to say: " + KelvaroqImport.SavesKept);
        Shell.ImportSaidChecks(Path.Combine(root,"said"));
        Console.WriteLine(Suite + ": one save in Coroq keeps out only the one of its name, which is said with a way to the saves");
    }

    static void Unread(string root) {
        var pc = new Pc(root);
        string held = Path.Combine(pc.FromLocal,Slot), other = Path.Combine(pc.From,"games.json");
        Put(other,"{}");
        using (new FileStream(held,FileMode.Open,FileAccess.ReadWrite,FileShare.None)) pc.Run();
        Need(KelvaroqImport.Imported && KelvaroqImport.Library && !Directory.Exists(Path.Combine(pc.ToLocal,SaveFolder)) && !pc.Staged && KelvaroqImport.Trouble.Message == "kelvaroqImportPartly"
            && Equals(KelvaroqImport.Trouble.Args[0],1) && ((string)KelvaroqImport.Trouble.Args[1]).EndsWith("SAVE_1~00ff",StringComparison.Ordinal),"a save in use: " + pc.Heard);
        File.Delete(Path.Combine(pc.To,"games.json"));
        using (new FileStream(held,FileMode.Open,FileAccess.ReadWrite,FileShare.None)) pc.Run();
        Need(!File.Exists(Path.Combine(pc.To,"games.json")) && KelvaroqImport.Trouble != null,"a file deleted in Coroq came back: " + pc.Heard);
        pc.Run();
        Need(File.Exists(Path.Combine(pc.ToLocal,Slot)) && !File.Exists(Path.Combine(pc.To,"games.json")) && KelvaroqImport.Trouble == null && !KelvaroqImport.Imported,"the save left out not copied later: " + pc.Heard);
        pc.Run();
        Need(KelvaroqImport.Said.Count == 0,"imported again: " + pc.Heard);
        var never = new Pc(root + "-never");
        using (new FileStream(Path.Combine(never.FromLocal,Slot),FileMode.Open,FileAccess.ReadWrite,FileShare.None)) {
            for (int i = 0; i < KelvaroqImport.MostTries; i++) { never.Run(); Need(KelvaroqImport.Trouble != null,"try " + i + ": " + never.Heard); }
            never.Run();
            Need(KelvaroqImport.Trouble == null && KelvaroqImport.Said.Count == 0,"a file never readable tried for ever: " + never.Heard);
        }
        Console.WriteLine(Suite + ": a file in use left out alone, tried again " + KelvaroqImport.MostTries + " starts at most; nothing deleted since in Coroq comes back");
    }

    static void Room(string root) {
        var pc = new Pc(root);
        KelvaroqImport.FreeSpace = folder => 100L << 20;
        pc.Run();
        Need(pc.Untouched && KelvaroqImport.Trouble.Message == "kelvaroqImportNoRoom" && !KelvaroqImport.Imported,"no room: " + pc.Heard);
        KelvaroqImport.FreeSpace = FormerFolders.Free;
        pc.Run();
        Need(pc.Whole,"the import once there is room: " + pc.Heard);
        Console.WriteLine(Suite + ": without room nothing is copied, and the import waits");
    }

    static void Linked(string root) {
        var pc = new Pc(root);
        string data = Path.Combine(pc.FromLocal,"data"), away = Path.Combine(root,"other-disk","data");
        Directory.CreateDirectory(Path.GetDirectoryName(away));
        Directory.Move(data,away);
        using (var p = Process.Start(new ProcessStartInfo("cmd.exe","/c mklink /J \"" + data + "\" \"" + away + "\"") { CreateNoWindow = true, UseShellExecute = false, RedirectStandardOutput = true })) p.WaitForExit();
        if (!Directory.Exists(data)) { Console.WriteLine(Suite + ": no junction made here, that case not run"); return; }
        using (var p = Process.Start(new ProcessStartInfo("cmd.exe","/c mklink /J \"" + Path.Combine(pc.FromLocal,"loop") + "\" \"" + pc.Local + "\"") { CreateNoWindow = true, UseShellExecute = false, RedirectStandardOutput = true })) p.WaitForExit();
        pc.Run();
        Need(pc.Whole && !Directory.Exists(Path.Combine(pc.ToLocal,"loop")) && (File.GetAttributes(Path.Combine(pc.ToLocal,"data")) & FileAttributes.ReparsePoint) == 0,"a data folder moved to another disk through a link: " + pc.Heard);
        Directory.Delete(data); Directory.Delete(Path.Combine(pc.FromLocal,"loop"));
        Console.WriteLine(Suite + ": saves moved to another disk through a link copied, a link back to the folder left out");
    }

    static void Together(string root) {
        var pc = new Pc(root);
        using (new FileStream(Path.Combine(pc.Roaming,"Coroq-import.lock"),FileMode.Create,FileAccess.ReadWrite,FileShare.None)) pc.Run();
        Need(pc.Untouched && KelvaroqImport.Elsewhere && !KelvaroqImport.Imported,"two at once: " + pc.Heard);
        pc.Run();
        Need(pc.Whole && !KelvaroqImport.Elsewhere,"after another import: " + pc.Heard);
        Console.WriteLine(Suite + ": one import at a time");
    }

    static void Shown() {
        foreach (string code in Locale.Codes) {
            var words = new Locale(code);
            var view = new ImportWindow.View(words,true);
            Need(view.Line.Text.Trim().Length == 0,code + ": sizes before they are known: " + view.Line.Text);
            view.Show(3L << 20,1200L << 20);
            Need(view.Line.Text.Contains(3.ToString("N0",words.Culture)) && view.Line.Text.Contains(1200.ToString("N0",words.Culture)),code + ": " + view.Line.Text);
        }
        int delay = ImportWindow.DelayMs;
        try {
            ImportWindow.DelayMs = 30000;
            bool ran = false;
            ImportWindow.Run(() => { throw new InvalidOperationException("a window for a short import"); },true,progress => { progress(1,2); ran = true; },() => {});
            Need(ran,"the import did not run");
            string heard = null;
            try { ImportWindow.Run(null,true,progress => { throw new Cut(); },null); } catch (Cut) { heard = "cut"; }
            Need(heard == "cut","an error of the import lost on its thread");
        } finally { ImportWindow.DelayMs = delay; }
        Console.WriteLine(Suite + ": the window says how much is copied in " + Locale.Codes.Length + " languages, and only for an import that lasts");
    }
}
internal sealed partial class Shell {
    internal static void ImportSaidChecks(string root) {
        bool still = Motion.Still, library = KelvaroqImport.Library; int before = KelvaroqImport.SavesKept;
        UiContext(); Motion.Still = true;
        try {
            foreach (string code in Locale.Codes) foreach (int kept in new[]{ 0,1,2 }) foreach (bool all in new[]{ true,false }) {
                string place = Path.Combine(root,code + kept + all), home = Directory.CreateDirectory(Path.Combine(place,"home")).FullName, said = code + ", " + kept + " kept" + (all ? ", the library too" : "");
                var shell = new Shell(home,new Preferences { onboarded = true, language = code, data = Path.Combine(place,"data"), cache = Path.Combine(place,"cache"), lastVersion = Product.Version, whatsNewSeen = Product.Version,
                    library = new List<GameEntry> { new GameEntry { path = Path.Combine(place,"game","game.exe"), title = "Game" } } },false);
                KelvaroqImport.Library = all; KelvaroqImport.SavesKept = kept;
                shell.ImportSaid();
                if (kept == 0 && !all) { if (shell.toastHost.Children.Count > 0) throw new InvalidOperationException("kelvaroqImport: " + said + ": something said"); continue; }
                string text = String.Join(" | ",LogicalTexts(shell.toastHost));
                var go = LogicalAll<Button>(shell.toastHost).SingleOrDefault(b => System.Windows.Automation.AutomationProperties.GetName(b) == shell.T("gameTabSaves"));
                if (text.Contains(shell.T("kelvaroqImport")) != all || text.Contains("{") || (go != null) != (kept > 0) || (kept > 0) != text.Contains(kept == 1 ? shell.T("kelvaroqImportKeptOne") : shell.T("kelvaroqImportKeptMany",kept)))
                    throw new InvalidOperationException("kelvaroqImport: " + said + ": " + text);
                if (go == null) continue;
                go.RaiseEvent(new System.Windows.RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
                if (shell.page != "details" || shell.detailsTab != "saves") throw new InvalidOperationException("kelvaroqImport: " + said + ": the button leads to " + shell.page + ", " + shell.detailsTab);
            }
        } finally { Motion.Still = still; KelvaroqImport.Library = library; KelvaroqImport.SavesKept = before; }
    }
}
}
