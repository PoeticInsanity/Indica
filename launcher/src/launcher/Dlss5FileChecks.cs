// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.AccessControl;
using System.Security.Principal;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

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

    internal sealed class Stand : IDisposable {
        readonly int at = Array.FindIndex(NvidiaFiles.Table,p => p.Name == NvidiaFiles.NeuralRendering);
        readonly NvidiaFiles.Pin kept;
        internal readonly byte[] Shipped = Made('N','D',400000,60), Newer = Made('N','D',410000,61);
        internal Stand() {
            kept = NvidiaFiles.Table[at];
            string sha;
            using (var stream = new MemoryStream(Shipped)) sha = Files.Hash(stream);
            NvidiaFiles.Table[at] = new NvidiaFiles.Pin(kept.Name,Shipped.Length,sha,kept.Subject,kept.Thumbprint) { Versions = kept.Versions };
            NvidiaFiles.SignerProbe = path => { int c = At(path,0); return c == 'N' ? ByNvidia(path) : c == 'A' ? ByAnother(path) : null; };
            Dlss5File.ModelProbe = path => { int c = At(path,1); return c == 'D' ? Dlss5File.Model : c == 'S' ? "DLSS" : ""; };
        }
        static int At(string path,int i) { using (var stream = File.OpenRead(path)) { stream.Position = i; return stream.ReadByte(); } }
        internal static byte[] Made(char signer,char model,int size,int seed) { var bytes = Bytes(size,seed); bytes[0] = (byte)signer; bytes[1] = (byte)model; return bytes; }
        public void Dispose() { NvidiaFiles.Table[at] = kept; NvidiaFiles.SignerProbe = null; Dlss5File.ModelProbe = null; NvidiaFiles.Forget(); }
    }

    static void Choosing(string root) {
        string file = NvidiaFiles.NeuralRendering, folder = Path.Combine(root,"dlss5-choice","native","streamline"), to = Path.Combine(folder,file);
        string downloads = Directory.CreateDirectory(Path.Combine(root,"dlss5-choice","downloads")).FullName;
        var then = new DateTime(2026,1,2,3,4,6,DateTimeKind.Utc);
        Func<bool> idle = () => false;
        using (var stand = new Stand()) {
            Func<string,byte[],string> given = (name,bytes) => { string path = Path.Combine(downloads,name); File.WriteAllBytes(path,bytes); File.SetLastWriteTimeUtc(path,then); return path; };
            Action<string,byte[],bool,Func<bool>,string> taken = (name,bytes,exact,busy,what) => {
                string path = given(name,bytes);
                Dlss5File.Take(path,folder,exact,busy);
                Need(File.ReadAllBytes(to).SequenceEqual(bytes) && Directory.GetFileSystemEntries(folder).Length == 1,what + ": in place, alone in its folder");
                Need(File.ReadAllBytes(path).SequenceEqual(bytes) && File.GetLastWriteTimeUtc(path) == then,what + ": the file chosen is as it was");
            };
            Action<string,byte[],bool,Func<bool>,string,string> refused = (name,bytes,exact,busy,why,what) => {
                string path = given(name,bytes);
                var before = File.Exists(to) ? File.ReadAllBytes(to) : null;
                Problem problem = null;
                try { Dlss5File.Take(path,folder,exact,busy); } catch (Problem e) { problem = e; }
                Need(problem != null && problem.Message == why,what + ": " + why + ", not " + (problem == null ? "taken" : problem.Message));
                Need(Locale.Codes.All(code => new Locale(code).Error(problem).Length > 0),what + ": a sentence in every language");
                Need(before == null ? !File.Exists(to) : File.ReadAllBytes(to).SequenceEqual(before),what + ": what was in place is left alone");
                Need(!Directory.Exists(folder) || !Directory.GetFiles(folder,"*.part").Any(),what + ": nothing left half written");
                Need(File.ReadAllBytes(path).SequenceEqual(bytes) && File.GetLastWriteTimeUtc(path) == then,what + ": the file chosen is as it was");
            };
            byte[] changed = Stand.Made('U','D',400000,62), broken = Stand.Made('U','-',9000,63), foreign = Stand.Made('A','D',400000,64), dlss = Stand.Made('N','S',20000,65), program = Stand.Made('U','S',20000,66);
            foreach (bool exact in new[]{true,false}) {
                refused(file,stand.Shipped,exact,() => true,"repairLater","the game runs");
                refused("nvngx_dlss.dll",dlss,exact,idle,"dlss5FileOther","another file of NVIDIA");
                refused(file,dlss,exact,idle,"dlss5FileOther","another file of NVIDIA under this name");
                refused(file,program,exact,idle,"dlss5FileOther","a file of somebody else under this name");
                refused("notes.dll",broken,exact,idle,"dlss5FileOther","a file that says nothing of itself");
                refused(file,broken,exact,idle,"nvidiaFileChanged","a download cut short");
                refused(file,changed,exact,idle,"nvidiaFileChanged","a file changed since NVIDIA signed it");
                refused(file,foreign,exact,idle,"nvidiaFileUnsigned","a file signed by another publisher");
            }
            refused(file,stand.Newer,true,idle,"dlss5NotForRtx40","another version for an RTX 40");
            Need(!Directory.Exists(folder),"nothing written before a file is taken");

            taken(file,stand.Shipped,true,idle,"the shipped file, its folder missing");
            Need(NvidiaFiles.Known(folder,file) == NvidiaFiles.State.Verified,"known as good at once");
            File.WriteAllBytes(to,changed); File.SetAttributes(to,FileAttributes.ReadOnly);
            taken("nvngx_dlssnr (1).dll",stand.Shipped,false,idle,"under another name, over a changed file that is read-only");
            taken(file,stand.Newer,false,idle,"another version for an RTX 50");
            Need(NvidiaFiles.Known(folder,file) == NvidiaFiles.State.OtherVersion,"known as another version at once");
            refused(file,stand.Newer,true,idle,"dlss5NotForRtx40","another version for an RTX 40, one already there");
            Dlss5File.Take(to,folder,false,idle);
            Need(File.ReadAllBytes(to).SequenceEqual(stand.Newer),"the file in place chosen itself");

            int asked = 0;
            refused(file,stand.Shipped,true,() => ++asked > 1,"repairLater","the game starts during the copy");
            using (File.Open(to,FileMode.Open,FileAccess.Read,FileShare.Read)) refused(file,stand.Shipped,true,idle,"repairLocked","the file in place held by another program");
            string busyPath = given("held.dll",stand.Shipped);
            using (File.Open(busyPath,FileMode.Open,FileAccess.Write,FileShare.Read)) {
                Problem problem = null;
                try { Dlss5File.Take(busyPath,folder,true,idle); } catch (Problem e) { problem = e; }
                Need(problem != null && problem.Message == "repairLocked" && (string)problem.Args[0] == "held.dll","a file still being written");
            }
            try {
                Dlss5File.Free = f => 5L << 20;
                refused(file,stand.Shipped,true,idle,"repairNoRoom","a full disk, known before");
                Dlss5File.Free = FormerFolders.Free;
                Dlss5File.Copy = (input,output) => { output.Write(stand.Shipped,0,1000); throw new IOException("full",unchecked((int)0x80070070)); };
                refused(file,stand.Shipped,true,idle,"repairNoRoom","a disk that fills up during the copy");
                Dlss5File.Copy = (input,output) => { string sha = Files.Hash(input,output); output.Position = 5000; output.WriteByte((byte)(stand.Shipped[5000] ^ 1)); return sha; };
                refused(file,stand.Shipped,true,idle,"repairFailed","a copy that is not the file");
            } finally { Dlss5File.Free = FormerFolders.Free; Dlss5File.Copy = Files.Hash; }
            var rule = new FileSystemAccessRule(WindowsIdentity.GetCurrent().User,FileSystemRights.CreateFiles | FileSystemRights.CreateDirectories,AccessControlType.Deny);
            var rights = Directory.GetAccessControl(folder);
            rights.AddAccessRule(rule); Directory.SetAccessControl(folder,rights);
            try { refused(file,stand.Shipped,true,idle,"repairUnwritable","a folder that cannot be written"); }
            finally { rights = Directory.GetAccessControl(folder); rights.RemoveAccessRule(rule); Directory.SetAccessControl(folder,rights); }
            taken(file,stand.Shipped,true,idle,"the shipped file, once all is well");
        }
        Console.WriteLine("dlss5File: a file chosen by hand: taken whole or refused with its reason, the one in place and the one chosen left alone");
    }

    internal static void Run(string root) { States(root); Folders(root); Choosing(root); }
}

internal sealed partial class Shell {
    static readonly NvidiaFiles.State[] NeuralBroken = {NvidiaFiles.State.Missing,NvidiaFiles.State.Modified,NvidiaFiles.State.SignatureInvalid};

    static void BackByHand(string root,string home,Action<bool,string> need) {
        string file = NvidiaFiles.NeuralRendering, folder = Directory.CreateDirectory(Path.Combine(root,"dlss5-title")).FullName, title = Path.Combine(folder,"title.exe");
        File.WriteAllText(Path.Combine(folder,"MicrosoftGame.config"),"<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(title,"a stand-in, not a title");
        try {
            NvidiaFiles.Imposed[file] = NvidiaFiles.State.Verified;
            var shell = ShellIn(home,new Preferences { onboarded = true, language = "en" });
            shell.current = shell.AddGame(title);
            shell.hardware = Hardware.Sample();
            shell.hardware.gpus[0].name = Dlss5FileChecks.Rtx50; shell.hardware.gpus[0].vendor = 0x10de; shell.hardware.gpus[0].vram = 16L << 30;
            string path = GraphicsSettings.PathIn(shell.TitleHome(shell.current)), on = shell.M("on");
            shell.RowChoose("dlss_nr",Array.IndexOf(shell.RowNow("dlss_nr").Labels,on));
            string kept = File.ReadAllText(path);
            need(GraphicsSettings.Load(shell.TitleHome(shell.current)).SwitchWord("dlss_nr") == "on","On written in the settings");
            shell.SharedChanged();
            Func<SettingRow> row = () => shell.pane.Rows["dlss_nr"].Now;
            Func<int> free = () => LogicalAll<RadioButton>(shell.pane.Rows["dlss_nr"].Control).Count(b => b.IsEnabled);

            NvidiaFiles.Imposed[file] = NvidiaFiles.State.Missing;
            shell.RowSaid("dlss_nr");
            var held = row();
            need(held.Warn != null && free() == 1 && held.Value == on && File.ReadAllText(path) == kept,"the file gone: held, the settings as they were");
            shell.SharedChanged();
            need(row() == held,"nothing drawn again while the file is still missing");
            NvidiaFiles.Imposed[file] = NvidiaFiles.State.Verified;
            shell.SharedChanged();
            need(row() != held && row().Warn == null && free() == 3 && row().Value == on && File.ReadAllText(path) == kept,"the file put back by hand: free as soon as the window is back in front, On as before");
            Console.WriteLine("dlss5File: the settings file is left alone, and a file put back by hand frees the row without a restart");
            ReadWhereOffered(shell,root,need);
        } finally { NvidiaFiles.Forget(); }
    }
    static void ReadWhereOffered(Shell shell,string root,Action<bool,string> need) {
        string file = NvidiaFiles.NeuralRendering;
        var read = new List<string>();
        Func<string,int,string> drawn = (card,vendor) => {
            EngineFolderProbe = Path.Combine(root,"dlss5-read",card);
            string at = Path.Combine(Directory.CreateDirectory(Path.Combine(EngineFolderProbe,"streamline")).FullName,file);
            File.WriteAllBytes(at,Dlss5FileChecks.Bytes(512,52));
            shell.hardware.gpus[0].name = card; shell.hardware.gpus[0].vendor = vendor;
            shell.RowSaid("dlss_nr");
            return at;
        };
        try {
            NvidiaFiles.Forget();
            NvidiaFiles.SignerProbe = f => { lock (read) read.Add(f); return Dlss5FileChecks.ByNvidia(f); };
            var without = new Dictionary<string,int> { { "NVIDIA GeForce RTX 3070",0x10de }, { "AMD Radeon RX 9070 XT",0x1002 }, { "Intel(R) Arc(TM) B580 Graphics",0x8086 } };
            foreach (var card in without) { drawn(card.Key,card.Value); need(!shell.pane.Rows.ContainsKey("dlss_nr"),card.Key + ": no row for DLSS 5"); need(shell.RowNow("keys.Dlss5").Lock == shell.M("bind.Dlss5.why"),card.Key + ": its key greyed, and why"); }
            string offered = drawn(Dlss5FileChecks.Rtx50,0x10de);
            need(shell.RowNow("keys.Dlss5").Lock == null,"its key free on an RTX 50");
            PumpUntil(() => { lock (read) return read.Contains(offered); },20000,"dlss5File: the file read on an RTX 50");
            lock (read) need(read.Where(f => Path.GetFileName(f) == file).SequenceEqual(new[]{offered}),"read once, and only where DLSS 5 is offered (" + String.Join(", ",read) + ")");
        } finally { NvidiaFiles.SignerProbe = null; EngineFolderProbe = null; }
        Console.WriteLine("dlss5File: the file is read on a card that has DLSS 5, and left unread on the others");
    }
    internal static void Dlss5FileWindowChecks(string root,string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("dlss5File: " + what); };
        UiContext();
        Motion.Still = true;
        NvidiaFiles.Forget();
        string file = NvidiaFiles.NeuralRendering, engine = Path.Combine(root,"dlss5-window","native");
        try {
            EngineFolderProbe = engine;
            foreach (string code in Locale.Codes) {
                bool whole = code == "en";
                var shell = SettingsWindow(home,code);
                need(shell.locale.Code == code,code + ": the window in its language");
                Action<string,string,Dictionary<string,object>> build = (card,word,caps) => {
                    var g = GraphicsSettings.Defaults(); g.SetSwitch("dlss_nr",word);
                    shell.CardIs(card,0x10de,16,caps,g);
                };
                Func<string> saved = () => shell.demoGraphics.SwitchWord("dlss_nr");
                string off = shell.M("off"), on = shell.M("on"), auto = shell.M("menu.sw.auto"), folder = Unbroken(Path.Combine(engine,"streamline"));
                string note = shell.T("dlss5OtherVersion",file), rtx40 = shell.T("dlss5NotForRtx40",file);
                var fixes = new[]{shell.T("repair"),shell.T("chooseFile")};

                foreach (string word in whole ? new[]{"on","auto","off"} : new[]{"on"}) {
                    bool every = whole && word == "on";
                    string chosen = word == "on" ? on : word == "auto" ? auto : off;
                    Action<string,string> held = (why,what) => {
                        var said = shell.RowSaid("dlss_nr");
                        var row = shell.pane.Rows["dlss_nr"].Now;
                        var choices = LogicalAll<RadioButton>(shell.pane.Rows["dlss_nr"].Control).ToDictionary(b => (string)b.Content);
                        need(row.Free && row.Value == chosen && row.Asks && row.Warn != null && row.Warn.StartsWith(why,StringComparison.Ordinal) && row.Warn.Contains(file) && row.Warn.Contains(folder),
                            what + ": the reason, the file and its folder (" + row.Warn + ")");
                        need(said.Contains(row.Warn) && LogicalAll<Button>(shell.pane.Help).Select(NameOf).Where(fixes.Contains).SequenceEqual(fixes),what + ": said beside the row, with what mends it");
                        need(choices[off].IsEnabled && !choices[on].IsEnabled && !choices[auto].IsEnabled && choices[chosen].IsChecked == true,what + ": Off alone can be chosen, " + word + " still shown");
                        need((string)choices[on].ToolTip == row.Warn && ToolTipService.GetShowOnDisabled(choices[on]),what + ": the reason under the pointer");
                        need(saved() == word && row.Facts.Count == 0,what + ": the saved choice kept (" + saved() + "), no memory said for what cannot run");
                    };
                    foreach (var state in every ? NeuralBroken : new[]{NvidiaFiles.State.Missing}) {
                        NvidiaFiles.Imposed[file] = state;
                        build(state == NvidiaFiles.State.Modified ? Dlss5FileChecks.Rtx40 : Dlss5FileChecks.Rtx50,word,null);
                        held(shell.T(NvidiaFiles.SentenceKey(state),file),code + " " + word + " " + state);
                    }
                    NvidiaFiles.Imposed[file] = NvidiaFiles.State.OtherVersion;
                    build(Dlss5FileChecks.Rtx40,word,null);
                    held(rtx40,code + " " + word + " another version on an RTX 40");

                    Action<string,bool> free = (what,noted) => {
                        var said = shell.RowSaid("dlss_nr");
                        var row = shell.pane.Rows["dlss_nr"].Now;
                        need(row.Free && !row.Asks && row.Warn == null && row.FixLabel == null && row.Value == chosen && !LogicalAll<Button>(shell.pane.Help).Select(NameOf).Any(fixes.Contains),what + ": free");
                        need(LogicalAll<RadioButton>(shell.pane.Rows["dlss_nr"].Control).Count(b => b.IsEnabled) == 3 && saved() == word,what + ": every choice, the saved one kept");
                        need(said.Contains(note) == noted,what + ": the note about the version");
                    };
                    build(Dlss5FileChecks.Rtx50,word,null);
                    free(code + " " + word + " another version on an RTX 50",true);
                    if (!every) continue;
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
                if (!whole) continue;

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
        BackByHand(root,home,need);
        ChosenByHand(root,home,need);
    }
    static void ChosenByHand(string root,string home,Action<bool,string> need) {
        string file = NvidiaFiles.NeuralRendering, engine = Path.Combine(root,"dlss5-hand","native"), downloads = Directory.CreateDirectory(Path.Combine(root,"dlss5-hand","downloads")).FullName;
        string to = Path.Combine(engine,"streamline",file), good = Path.Combine(downloads,"good.dll"), newer = Path.Combine(downloads,"newer.dll"), wrong = Path.Combine(downloads,"nvngx_dlss.dll");
        try {
            EngineFolderProbe = engine;
            using (var stand = new Dlss5FileChecks.Stand()) {
                File.WriteAllBytes(good,stand.Shipped); File.WriteAllBytes(newer,stand.Newer); File.WriteAllBytes(wrong,Dlss5FileChecks.Stand.Made('N','S',20000,67));
                foreach (string code in new[]{"en","fr"}) foreach (string card in new[]{Dlss5FileChecks.Rtx50,Dlss5FileChecks.Rtx40}) {
                    if (File.Exists(to)) File.Delete(to);
                    NvidiaFiles.Forget();
                    var shell = SettingsWindow(home,code);
                    var g = GraphicsSettings.Defaults(); g.SetSwitch("dlss_nr","on");
                    shell.CardIs(card,0x10de,16,null,g);
                    string where = code + " " + card, choose = shell.T("chooseFile");
                    var engines = new int[0];
                    EnginePidsProbe = () => engines;
                    Action<bool,string> row = (free,what) => {
                        var now = shell.pane.Rows["dlss_nr"].Now;
                        bool fits = LogicalAll<RadioButton>(shell.pane.Rows["dlss_nr"].Control).Count(b => b.IsEnabled) == (free ? 3 : 1);
                        need(fits && now.Asks == !free && shell.demoGraphics.SwitchWord("dlss_nr") == "on" && now.Value == shell.M("on"),where + ", " + what + ": " + (free ? "free" : "held") + ", On kept");
                    };
                    Action<string,string> pick = (path,said) => {
                        shell.RowSaid("dlss_nr"); shell.toastHost.Children.Clear();
                        NeuralFileProbe = () => path;
                        LogicalAll<Button>(shell.pane.Help).Single(b => NameOf(b) == choose).RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                        PumpUntil(() => !shell.working,20000,"the file chosen by hand");
                        var words = LogicalTexts(shell.toastHost).ToList();
                        need(said == null ? !words.Contains(shell.T("failedTitle")) : words.Any(w => w.Contains(said)),where + ", " + (path ?? "nothing") + ": " + String.Join(" | ",words));
                    };
                    shell.RowSaid("dlss_nr"); row(false,"no file");
                    pick(null,null); row(false,"nothing chosen");
                    pick(wrong,shell.T("dlss5FileOther",Path.GetFileName(wrong))); row(false,"another file");
                    engines = new[]{4};
                    pick(good,shell.T("repairLater")); row(false,"the game runs");
                    engines = new int[0];
                    shell.playing = true; shell.playGame = shell.current;
                    try { pick(good,shell.T("whilePlaying")); } finally { shell.playing = false; shell.playGame = null; }
                    row(false,"a game started here"); need(!File.Exists(to),where + ": nothing copied yet");
                    if (card == Dlss5FileChecks.Rtx40) { pick(newer,shell.T("dlss5NotForRtx40",file)); row(false,"another version"); pick(good,null); }
                    else pick(newer,null);
                    row(true,"a good file, without a restart");
                    need(File.ReadAllBytes(to).SequenceEqual(card == Dlss5FileChecks.Rtx40 ? stand.Shipped : stand.Newer),where + ": the file is in place");
                }
            }
        } finally { EngineFolderProbe = null; NeuralFileProbe = null; EnginePidsProbe = null; NvidiaFiles.Forget(); }
        Console.WriteLine("dlss5File: the window: a file chosen by hand frees the row at once, a wrong one or a game that runs is said and changes nothing");
    }
}
}
