// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

namespace Coroq {
internal static class TrueKeysChecks {
    internal static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("trueKeys: " + what); }
    static byte[] Dll(string says,params string[] exports) { return ModFilesChecks.Library(0x8664,0x20B,0x2022,exports).Concat(Encoding.ASCII.GetBytes(says)).ToArray(); }

    internal static void Run(string root) {
        string game = Directory.CreateDirectory(Path.Combine(root,"trueKeys","Content")).FullName, exe = Path.Combine(game,"title.exe");
        string loader = Path.Combine(game,TrueKeys.Loader), kept = Path.Combine(game,TrueKeys.GameLoader), status = Path.Combine(game,TrueKeys.Status);
        int hours = 0;
        Action<byte[]> put = image => { File.WriteAllBytes(loader,image); File.SetLastWriteTimeUtc(loader,new DateTime(2026,1,1,0,0,0,DateTimeKind.Utc).AddHours(++hours)); };
        Need(TrueKeys.In(null) == null && TrueKeys.Beside(null) == null && TrueKeys.Beside("a|b\\title.exe") == null && TrueKeys.In(Path.Combine(root,"nowhere")) == null && TrueKeys.In(game) == null,
            "nothing in the folder");
        var others = new Dictionary<string,byte[]> { {"the game's own loader",Dll("truekeys-runtime 0.6.2","ffxQuery")}, {"no library",Encoding.ASCII.GetBytes("truekeys-runtime 0.6.2 " + TrueKeys.Entry)},
            {"an empty file",new byte[0]}, {"another entry",Dll("",TrueKeys.Entry + "_old")}, {"32 bits",ModFilesChecks.Library(0x14C,0x10B,0x2102,TrueKeys.Entry)} };
        foreach (var other in others) { put(other.Value); Need(TrueKeys.In(game) == null && TrueKeys.Report(exe) == "not installed",other.Key); }

        put(Dll("\0x truekeys-runtime 0.6.2\0y","ffxQuery",TrueKeys.Entry));
        var found = TrueKeys.Beside(exe);
        Need(found != null && found.Version == "0.6.2" && !found.LoaderKept,"found by its entry, with its version, without the game's own loader");
        Need(TrueKeys.Report(exe) == "version 0.6.2, the game's own loader missing, never started","the report before its first start: " + TrueKeys.Report(exe));
        File.WriteAllText(kept,"");
        Need(TrueKeys.In(game).LoaderKept,"the game's own loader beside it");
        put(Dll("truekeys-runtime 0.7.0-beta.1 ","ffxQuery",TrueKeys.Entry));
        Need(TrueKeys.In(game).Version == "0.7.0-beta.1","another version put over it: read again");
        put(Dll("truekeys-runtime 012345678901234567890123456789",TrueKeys.Entry));
        Need(TrueKeys.In(game) != null && TrueKeys.In(game).Version == null && TrueKeys.Report(exe).StartsWith("version unknown, ",StringComparison.Ordinal),"no version it can read");
        File.WriteAllText(status,"# its status\r\nversion 0.6.1\r\nloads 3\r\nproblems 1\r\nnote line 5: unknown key sample-key\r\n");
        File.SetLastWriteTimeUtc(status,new DateTime(2026,2,3,4,5,6,DateTimeKind.Utc));
        Need(TrueKeys.In(game).Version == "0.6.1","the version its status says");
        string said = TrueKeys.Report(exe);
        Need(said == "version 0.6.1, the game's own loader kept, last status 2026-02-03T04:05:06.000Z, settings read 3, problems 1","its state for a report, none of its notes nor of the folder: " + said);
        Need(DiagnosticSystem.Describe(new Preferences { library = new List<GameEntry> { new GameEntry { path = exe }, new GameEntry() } },new Hardware(),new Product.Receipt(),new Locale("en"),false,
            new DiagnosticPrivacy(root,"SampleAccount","sample-host")).Contains("TrueKeys, game 1: " + said + Environment.NewLine + "TrueKeys, game 2: not installed"),"its state in the diagnostics of each game");

        foreach (string word in new[]{ "0","off","FALSE"," coroq " }) Need(TrueKeys.Forced(word) == TrueKeys.Ours,"COROQ_TRUEKEYS=" + word);
        foreach (string word in new[]{ "1","on","truekeys" }) Need(TrueKeys.Forced(word) == TrueKeys.Key,"COROQ_TRUEKEYS=" + word);
        Need(TrueKeys.Forced(null) == null && TrueKeys.Forced(" ") == null,"COROQ_TRUEKEYS not set");
        Folder(game,kept);
        Console.WriteLine("trueKeys: found by its entry in the game's folder, never by its size or its sum; its version from the file, else from its status; its state in the diagnostics without its notes; "
            + "the check of the game's files takes its loader and warns when the game's own is gone");
    }
    static void Folder(string game,string kept) {
        foreach (string name in GameFolder.Needed.Where(name => name != TrueKeys.Loader)) File.WriteAllText(Path.Combine(game,name),"");
        var ttpf = new FileInfo(Path.Combine(game,GameFolder.Ttpf)); ttpf.Directory.Create();
        using (var f = ttpf.Create()) f.SetLength(GameFolder.TtpfBytes);
        byte[] before = File.ReadAllBytes(Path.Combine(game,TrueKeys.Loader));
        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            Need(GameFolder.Rows(GameFolder.Inspect(game),l).Count == 0,code + ": a loader in the place of the game's, and nothing to say");
            File.Delete(kept);
            var rows = GameFolder.Rows(GameFolder.Inspect(game),l);
            Need(rows.Count == 1 && rows[0].Key == TrueKeys.Key && rows[0].State == CheckState.Warn && rows[0].Label == "TrueKeys" && rows[0].Value.Contains(TrueKeys.GameLoader)
                && rows[0].Advice == l.T("truekeysLoader"),code + ": the game's own loader gone, a warning");
            File.WriteAllText(kept,"");
        }
        Need(File.ReadAllBytes(Path.Combine(game,TrueKeys.Loader)).SequenceEqual(before),"the check put a file back");
    }
}

internal sealed partial class Shell {
    internal static void TrueKeysChecks(string home) {
        UiContext();
        bool still = Motion.Still; var probe = OpenProbe; string forced = Environment.GetEnvironmentVariable("COROQ_TRUEKEYS");
        var opened = new List<string>();
        Motion.Still = true; OpenProbe = url => opened.Add(url);
        Environment.SetEnvironmentVariable("COROQ_TRUEKEYS",null);
        try {
            foreach (string code in Locale.Codes) {
                var shell = SettingsWindow(home,code);
                try { shell.CheckTrueKeys(code,opened); }
                finally { TrueKeys.ForTests = null; Environment.SetEnvironmentVariable("COROQ_TRUEKEYS",null); shell.Close(); }
            }
        } finally { Motion.Still = still; OpenProbe = probe; Environment.SetEnvironmentVariable("COROQ_TRUEKEYS",forced); }
        Console.WriteLine("trueKeys: the Mods tab says whether it is there, its version and its page; the choice in a list there and in Controls, only when it is there; our rows of the keyboard and the mouse say who has them; "
            + Locale.Codes.Length + " languages");
    }
    void CheckTrueKeys(string code,List<string> opened) {
        Action<bool,string> need = (ok,what) => Coroq.TrueKeysChecks.Need(ok,code + ": " + what);
        string its = M("menu.sw.truekeys.has_it"), aside = M("menu.sw.truekeys.aside");
        var ours = new[]{ "keys.layout","keys.A","mouse.sensitivity","mouse.vehicle_camera","steering.vehicle","on_foot.aim","prompts.style","pad.ignore_kbm","mouse_raw_reclaim","vehicle_right_click" };
        Func<bool> free = () => ours.Concat(new[]{ "pad.bumper_yaw" }).All(id => RowNow(id).Lock == null);
        need(RowNow(TrueKeys.Key) == null && !RowsShown("controls").Contains(TrueKeys.Key) && free(),"not there: no row, and our rows free");
        OnMods();
        need(LogicalTexts(stage).Contains(Tied(T("truekeysNone"))) && !LogicalAll<ComboBox>(stage).Any(),"not there: said in the Mods tab, nothing to choose");
        ToItsPage(need,opened);

        TrueKeys.ForTests = new TrueKeys { Version = "0.6.2", LoaderKept = true };
        page = "details"; detailsTab = "settings";
        var row = RowNow(TrueKeys.Key);
        need(row != null && row.Kind == RowKind.Drop && row.Free && row.At == 0 && row.When == SettingRow.Next && row.Labels.SequenceEqual(new[]{ "TrueKeys","Indica" }) && RowsShown("controls").Contains(TrueKeys.Key),
            "there: its row in Controls, a list, TrueKeys chosen");
        need(FoundSettings("truekeys",RowsFor(current)).First().Key.Id == TrueKeys.Key,"there: the search finds it by its name");
        need(ours.All(id => RowNow(id).Lock == its) && RowNow("pad.bumper_yaw").Lock == aside && new[]{ "sticks.left_sensitivity","pad.menu_open","keys.files" }.All(id => RowNow(id).Lock == null),
            "there: our rows of the keyboard and the mouse say who has them, the controller's and the files of the keys stay");
        OnMods();
        need(LogicalTexts(stage).Contains(Tied(T("truekeysVersion","0.6.2"))) && !LogicalTexts(stage).Any(t => t != null && t.Contains(TrueKeys.GameLoader)),"there: its version in the Mods tab");
        var list = LogicalAll<ComboBox>(stage).Single();
        need(NameOf(list) == row.Label && list.SelectedIndex == 0 && list.IsEnabled,"there: the same choice in the Mods tab");
        list.SelectedIndex = 1;
        need(demoGraphics.SwitchWord(TrueKeys.Key) == TrueKeys.Ours && LogicalAll<ComboBox>(stage).Single() == list,"Coroq chosen in the Mods tab, the page not drawn again");
        need(RowNow(TrueKeys.Key).At == 1 && free(),"Coroq chosen: our rows free");
        RowNow(TrueKeys.Key).Pick(0);
        need(demoGraphics.SwitchWord(TrueKeys.Key) == TrueKeys.Key && RowNow("keys.layout").Lock == its,"TrueKeys chosen again");
        ToItsPage(need,opened);
        Environment.SetEnvironmentVariable("COROQ_TRUEKEYS","0");
        need(RowNow(TrueKeys.Key).At == 1 && !RowNow(TrueKeys.Key).Free && free(),"COROQ_TRUEKEYS=0: the row held, our rows free");
        Environment.SetEnvironmentVariable("COROQ_TRUEKEYS",null);

        OnMods();
        TrueKeys.ForTests = new TrueKeys();
        LookForTrueKeys();
        need(LogicalTexts(stage).Contains(Tied(T("truekeysHere"))) && LogicalTexts(stage).Any(t => t != null && t.Contains(TrueKeys.GameLoader) && t.Contains(Tied(T("truekeysLoader")))),
            "there without a version, and the game's own loader gone");
    }
    void OnMods() {
        view = new Size(1280,800);
        page = "details"; detailsTab = "mods"; lastPageFailure = null; Draw();
        if (lastPageFailure != null) throw new InvalidOperationException("the Mods tab: " + lastPageFailure);
    }
    void ToItsPage(Action<bool,string> need,List<string> opened) {
        opened.Clear();
        LogicalAll<Button>(stage).Single(b => NameOf(b) == T("truekeysPage")).RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
        need(opened.SequenceEqual(new[]{ ProductNames.KeysToolPage }),"its page: " + String.Join(", ",opened));
    }
}
}
