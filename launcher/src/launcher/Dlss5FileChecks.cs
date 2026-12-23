// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows.Controls;

namespace Coroq {
internal static class Dlss5FileChecks {
    internal const string Rtx50 = "NVIDIA GeForce RTX 5080", Rtx40 = "NVIDIA GeForce RTX 4070";
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("dlss5File: " + what); }

    internal static Authenticode.SignedBy ByNvidia(string path) { return new Authenticode.SignedBy(NvidiaFiles.NgxSubject,NvidiaFiles.NgxThumbprint,NvidiaFiles.Publisher); }
    internal static Authenticode.SignedBy ByAnother(string path) {
        return new Authenticode.SignedBy("CN=Another Publisher, O=Another Publisher, C=US","71F53A26BB1625E466727183409A30D03D7923DF","Another Publisher");
    }
    internal static byte[] Bytes(int size,int seed) { var bytes = new byte[size]; new Random(seed).NextBytes(bytes); return bytes; }

    static void States(string root) {
        string path = Path.Combine(Directory.CreateDirectory(Path.Combine(root,"dlss5-states")).FullName,NvidiaFiles.NeuralRendering);
        var bytes = Bytes(8192,50);
        File.WriteAllBytes(path,bytes);
        var pin = new NvidiaFiles.Pin(NvidiaFiles.NeuralRendering,bytes.Length,Updater.HashFile(path),NvidiaFiles.NgxSubject,NvidiaFiles.NgxThumbprint) { Versions = true };
        Func<string,Authenticode.SignedBy> later = f => new Authenticode.SignedBy(NvidiaFiles.NgxSubject.Replace("1005bk6","2039"),"0000000000000000000000000000000000000000",NvidiaFiles.Publisher), none = f => null;
        Action<NvidiaFiles.State,Func<string,Authenticode.SignedBy>,string> is_ = (state,signer,what) => {
            var found = NvidiaFiles.Check(pin,path,signer);
            Need(found == state,what + ": " + state + ", not " + found);
        };
        Need(NvidiaFiles.Check(pin,path + ".absent",ByNvidia) == NvidiaFiles.State.Missing,"no file");
        is_(NvidiaFiles.State.Verified,ByNvidia,"the shipped file");
        is_(NvidiaFiles.State.SignatureInvalid,ByAnother,"signed by another publisher");
        File.WriteAllBytes(path,Bytes(9000,51));
        is_(NvidiaFiles.State.OtherVersion,ByNvidia,"another version signed by NVIDIA");
        is_(NvidiaFiles.State.OtherVersion,later,"another version signed with a later certificate of NVIDIA");
        is_(NvidiaFiles.State.Modified,none,"another file whose signature is not valid");
        is_(NvidiaFiles.State.SignatureInvalid,ByAnother,"another file signed by another publisher");
        pin.Versions = false;
        is_(NvidiaFiles.State.Modified,ByNvidia,"another version of a file the engine wants as shipped");
        Need(NvidiaFiles.Table.Where(p => p.Versions).Select(p => p.Name).SequenceEqual(new[]{NvidiaFiles.NeuralRendering}),"the only file whose other versions the engine takes");
        Need(NvidiaFiles.SentenceKey(NvidiaFiles.State.OtherVersion) == null,"another version is no fault by itself");
        Console.WriteLine("dlss5File: missing, as shipped, another version signed by NVIDIA, modified, signed by another publisher");
    }

    static void Folders(string root) {
        string engine = Directory.CreateDirectory(Path.Combine(root,"dlss5-folders","native")).FullName, elsewhere = Directory.CreateDirectory(Path.Combine(root,"dlss5-folders","elsewhere")).FullName;
        var given = new Dictionary<string,string>();
        Func<string> found = () => Dlss5.Folder(engine,name => { string v; return given.TryGetValue(name,out v) ? v : null; });
        Action<string> put = folder => { Directory.CreateDirectory(folder); File.WriteAllText(Path.Combine(folder,NvidiaFiles.NeuralRendering),"x"); };
        Action<string,string> is_ = (folder,what) => { string at = found(); Need(at == folder,what + ": " + at); };
        string packaged = Path.Combine(engine,"streamline"), own = Path.Combine(engine,"dlssnr"), standard = Path.Combine(own,"standard");
        is_(packaged,"no file: the package's folder");
        foreach (string folder in new[]{engine,Path.Combine(engine,"dlss"),packaged,own,standard}) { put(folder); is_(folder,"the engine's order"); }
        given["COROQ_DLSS_NR_DIR"] = elsewhere;
        is_(standard,"a folder given without the file");
        put(elsewhere); is_(elsewhere,"a folder given");
        given.Clear(); given["COROQ_DLSS_NR_PATH"] = Path.Combine(elsewhere,NvidiaFiles.NeuralRendering);
        is_(elsewhere,"a file given");
        given["COROQ_DLSS_NR_PATH"] = "<|>";
        is_(standard,"a path that is none");
        given.Clear(); Directory.Delete(own,true); given["COROQ_DLSS_PATH"] = elsewhere;
        is_(elsewhere,"DLSS's own folder given");
        Console.WriteLine("dlss5File: the file is looked for where the engine takes it, in the same order");
    }

    internal static void Run(string root) { States(root); Folders(root); }
}

internal sealed partial class Shell {
    static readonly NvidiaFiles.State[] NeuralBroken = {NvidiaFiles.State.Missing,NvidiaFiles.State.Modified,NvidiaFiles.State.SignatureInvalid};

    internal static void Dlss5FileWindowChecks(string root,string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("dlss5File: " + what); };
        UiContext();
        Motion.Still = true;
        NvidiaFiles.Forget();
        string file = NvidiaFiles.NeuralRendering, engine = Path.Combine(root,"dlss5-window","native");
        try {
            EngineFolderProbe = engine;
            foreach (string code in Locale.Codes) {
                var shell = SettingsWindow(home,code);
                need(shell.locale.Code == code,code + ": the window in its language");
                Action<string,string,Dictionary<string,object>> build = (card,word,caps) => {
                    var g = GraphicsSettings.Defaults(); g.SetSwitch("dlss_nr",word);
                    shell.CardIs(card,0x10de,16,caps,g);
                };
                Func<string> saved = () => shell.demoGraphics.SwitchWord("dlss_nr");
                Func<List<RadioButton>> choices = () => LogicalAll<RadioButton>(shell.RowDrawn("dlss_nr").Control).ToList();
                Func<string,RadioButton> choice = label => choices().Single(b => (string)b.Content == label);
                Func<string,bool> offered = label => { shell.RowSaid("dlss_nr"); return LogicalAll<Button>(shell.pane.Help).Any(b => NameOf(b) == label); };
                string off = shell.M("off"), on = shell.M("on"), auto = shell.M("menu.sw.auto"), repair = shell.T("repair"), folder = Unbroken(Path.Combine(engine,"streamline"));
                string note = shell.T("dlss5OtherVersion",file), rtx40 = shell.T("dlss5NotForRtx40",file);

                foreach (string word in new[]{"on","auto","off"}) {
                    string chosen = word == "on" ? on : word == "auto" ? auto : off;
                    Action<string,string> held = (why,what) => {
                        var row = shell.RowNow("dlss_nr");
                        need(row.Free && row.Value == chosen && row.Asks && row.Warn != null && row.Warn.StartsWith(why,StringComparison.Ordinal) && row.Warn.Contains(file) && row.Warn.Contains(folder),
                            what + ": the reason, the file and its folder (" + row.Warn + ")");
                        need(shell.RowSaid("dlss_nr").Contains(row.Warn) && offered(repair),what + ": said beside the row, with Repair");
                        need(choice(off).IsEnabled && !choice(on).IsEnabled && !choice(auto).IsEnabled && choice(chosen).IsChecked == true,what + ": Off alone can be chosen, " + word + " still shown");
                        need((string)choice(on).ToolTip == row.Warn && ToolTipService.GetShowOnDisabled(choice(on)),what + ": the reason under the pointer");
                        need(saved() == word,what + ": the saved choice kept (" + saved() + ")");
                    };
                    foreach (var state in NeuralBroken) {
                        NvidiaFiles.Imposed[file] = state;
                        build(Rtx(state),word,null);
                        held(shell.T(NvidiaFiles.SentenceKey(state),file),code + " " + word + " " + state);
                    }
                    NvidiaFiles.Imposed[file] = NvidiaFiles.State.OtherVersion;
                    build(Dlss5FileChecks.Rtx40,word,null);
                    held(rtx40,code + " " + word + " another version on an RTX 40");

                    Action<string,bool> free = (what,said) => {
                        var row = shell.RowNow("dlss_nr");
                        need(row.Free && !row.Asks && row.Warn == null && row.FixLabel == null && row.Value == chosen && !offered(repair),what + ": free");
                        need(choices().All(b => b.IsEnabled) && saved() == word,what + ": every choice, the saved one kept");
                        need(shell.RowSaid("dlss_nr").Contains(note) == said,what + ": the note about the version");
                    };
                    build(Dlss5FileChecks.Rtx50,word,null);
                    free(code + " " + word + " another version on an RTX 50",true);
                    build(Dlss5FileChecks.Rtx40,word,Files.Json.Deserialize<Dictionary<string,object>>("{\"neural_rendering\":{\"unofficial\":false}}"));
                    free(code + " " + word + " another version NVIDIA itself runs on an RTX 40",true);
                    foreach (var state in new[]{NvidiaFiles.State.Verified,NvidiaFiles.State.Unknown}) foreach (string card in new[]{Dlss5FileChecks.Rtx50,Dlss5FileChecks.Rtx40}) {
                        NvidiaFiles.Imposed[file] = state;
                        build(card,word,null);
                        free(code + " " + word + " " + state + " on " + card,false);
                    }
                    try {
                        Environment.SetEnvironmentVariable(NvidiaFiles.Switch,"0");
                        NvidiaFiles.Imposed[file] = NvidiaFiles.State.Missing;
                        build(Dlss5FileChecks.Rtx50,word,null);
                        free(code + " " + word + " COROQ_NVIDIA_FILE_CHECK=0",false);
                    } finally { Environment.SetEnvironmentVariable(NvidiaFiles.Switch,null); }
                }

                NvidiaFiles.Imposed[file] = NvidiaFiles.State.Missing;
                build(Dlss5FileChecks.Rtx50,"on",null);
                shell.RowChoose("dlss_nr",Array.IndexOf(shell.RowNow("dlss_nr").Labels,auto));
                need(saved() == "on",code + ": Auto cannot be chosen without the file");
                shell.RowChoose("dlss_nr",Array.IndexOf(shell.RowNow("dlss_nr").Labels,off));
                need(saved() == "off",code + ": Off can");
                try {
                    Environment.SetEnvironmentVariable("COROQ_DLSS_NR","on");
                    var row = shell.RowNow("dlss_nr");
                    need(row.Lock != null && row.Lock.Contains("COROQ_DLSS_NR") && row.Warn == null && row.FixLabel == null,code + ": held by its variable");
                } finally { Environment.SetEnvironmentVariable("COROQ_DLSS_NR",null); }
                NvidiaFiles.Imposed.Clear();
            }
        } finally { EngineFolderProbe = null; NvidiaFiles.Forget(); }
        Console.WriteLine("dlss5File: the window, nine languages: why with the file and its folder, Off alone free, the saved choice kept and back, another version free on an RTX 50, the switch at 0 as before");
    }
    static string Rtx(NvidiaFiles.State state) { return state == NvidiaFiles.State.Modified ? Dlss5FileChecks.Rtx40 : Dlss5FileChecks.Rtx50; }
}
}
