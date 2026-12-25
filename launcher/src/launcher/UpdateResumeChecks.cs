// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;

namespace Coroq {
internal static class UpdateResumeChecks {
    const string Suite = "updateResume", Feature = "COROQ_UPDATE_RESUME";
    const string Newer = KeptVersionChecks.Newer, Tag = "v" + Newer;
    static void Need(bool ok,string why) { if (!ok) throw new InvalidOperationException(Suite + ": " + why); }

    internal static void Run(string root) {
        string saved = Environment.GetEnvironmentVariable(Feature), kept = Environment.GetEnvironmentVariable(KeptVersion.Switch);
        var free = Updater.FreeSpace;
        int held = Updater.HeldSeconds, retries = Updater.LockedRetries;
        var settle = Updater.Settle;
        try {
            Environment.SetEnvironmentVariable(Feature,null);
            Environment.SetEnvironmentVariable(KeptVersion.Switch,null);
            Shared(Path.Combine(root,"shared"));
            Cuts(Path.Combine(root,"cuts"));
            Cuts(Path.Combine(root,"cuts-small"),true);
            Undone(Path.Combine(root,"undone"));
            Former(Path.Combine(root,"former"));
            Dropped(Path.Combine(root,"dropped"));
            Emptied(Path.Combine(root,"emptied"));
            Switched(Path.Combine(root,"switched"));
            Linkless(() => {
                Cuts(Path.Combine(root,"cuts-copied"));
                Undone(Path.Combine(root,"undone-copied"));
                Switched(Path.Combine(root,"switched-copied"));
                Console.WriteLine(Suite + ": the same cuts of an update, of a rollback and of a change of version on a disk that makes no hard link");
            });
            Damaged(Path.Combine(root,"damaged"));
            Refused(Path.Combine(root,"refused"));
            Held(Path.Combine(root,"held"),retries);
            Opened(Path.Combine(root,"opened"));
            Helpers(Path.Combine(root,"helpers"));
        } finally {
            Environment.SetEnvironmentVariable(Feature,saved); Environment.SetEnvironmentVariable(KeptVersion.Switch,kept);
            Updater.FreeSpace = free; Updater.HeldSeconds = held; Updater.LockedRetries = retries; Updater.Settle = settle;
            FileSwap.Step = null;
        }
    }

    static void Shared(string root) {
        const string before = "0.3.1-test.40", after = "0.3.1-test.41", tag = "v" + after;
        string queue = Path.Combine(root,"queue"), shared = Path.Combine(queue,"update.json");
        var store = new UpdateStore(queue,Path.Combine(root,"first"));
        var plan = UpdateStoreChecks.Plan(store,queue);
        foreach (string state in new[]{"staged","rolledback","reported"}) {
            plan.state = state;
            string snapshot = Files.Json.Serialize(plan);
            File.WriteAllText(shared,snapshot);
            Need(store.Ready(tag) == null && store.Pending() == null && File.ReadAllText(shared) == snapshot,"shared replay");
        }
        plan.state = "applied";
        File.WriteAllText(shared,Files.Json.Serialize(plan));
        Need(!Updater.RecoverIfInterrupted(store,after) && store.Pending().state == "applied","wait for the window");
        Updater.Confirm(store,after);
        Need(Files.Json.Deserialize<UpdateRecord>(File.ReadAllText(shared)).state == "confirmed","legacy confirmation");

        var local = UpdateStoreChecks.Plan(store,store.Root);
        store.Publish(local);
        Need(!Updater.RecoverIfInterrupted(store,before) && store.Ready(tag) != null,"staged restart");
        string file = Path.Combine(store.Install,"sample.txt");
        File.WriteAllText(file,"original");
        Updater.Apply(local,store);
        local.state = "applying";
        store.Save(local);
        Need(Updater.RecoverIfInterrupted(store,before) && File.ReadAllText(file) == "original","partial copy");
        Need(store.Load().reason == "interrupted" && store.Ready(tag) == null,"rollback");
        Environment.SetEnvironmentVariable(Feature,"0");
        store.Publish(UpdateStoreChecks.Plan(store,store.Root));
        Updater.Apply(store.Ready(tag),store);
        Need(Updater.RecoverIfInterrupted(store,after),"legacy behaviour");
        Environment.SetEnvironmentVariable(Feature,null);
        Console.WriteLine(Suite + ": staged, interrupted, confirmed");
    }

    internal static void Linkless(Action run) {
        var link = FileSwap.Link;
        FileSwap.Link = delegate { return false; };
        try { run(); } finally { FileSwap.Link = link; }
    }

    sealed class Cut : Exception {}
    static bool CutAt(int step,Action run) {
        int n = 0;
        FileSwap.Step = () => { if (n++ == step) throw new Cut(); };
        try { run(); return false; } catch (Cut) { return true; } finally { FileSwap.Step = null; }
    }
    static string Side(string file) {
        if (!File.Exists(file)) return "missing";
        string text = File.ReadAllText(file);
        return text.EndsWith(" " + Newer,StringComparison.Ordinal) ? "new" : text.EndsWith(" " + Product.Version,StringComparison.Ordinal) ? "old" : "torn";
    }
    static string Opening(KeptVersionChecks.Fixture f,string at) {
        string main = Side(Path.Combine(f.Install,ProductNames.Launcher)), desktop = Side(Path.Combine(f.Install,ProductNames.Desktop));
        Need((main == "old" || main == "new") && (desktop == "old" || desktop == "new"),at + ": no launcher left to start (" + main + ", " + desktop + ")");
        return desktop == "new" ? Newer : f.Current;
    }
    static bool Bare(KeptVersionChecks.Fixture f) {
        return !Directory.Exists(Updater.Incoming(f.Install)) && !Directory.GetDirectories(f.Install,ProductNames.MarkerPattern("backup-")).Any();
    }
    static string Restarted(KeptVersionChecks.Fixture f,string at) {
        string opening = Opening(f,at);
        bool undone = Updater.RecoverIfInterrupted(f.Store,opening);
        Updater.Confirm(f.Store,opening);
        var r = f.Store.Load();
        if (opening == Newer) {
            Need(!undone && f.Holds(f.New) && r.state == "done" && !Updater.PutBack(f.Store,opening),at + ": the new launcher started and its update was not completed (" + r.state + " " + r.reason + ")");
            var kept = KeptVersion.Find(f.Install,Newer);
            Need(kept != null && kept.Version == f.Current && KeptVersion.Verify(kept,f.Install,Newer) != null,at + ": the previous version not kept whole");
        } else Need(undone && f.Holds(f.Old) && r.state == "rolledback" && r.reason == "interrupted" && !Updater.PutBack(f.Store,opening),at + ": the old launcher started and its files were not put back (" + r.state + ")");
        Need(Bare(f),at + ": folders of the update left");
        Need(!Updater.RecoverIfInterrupted(f.Store,opening),at + ": recovered twice");
        return opening;
    }
    static KeptVersionChecks.Fixture Staged(string root,bool small = false) {
        var f = KeptVersionChecks.Prepare(root,Suite,false);
        if (small) KeptVersionChecks.StageSmall(f,Suite); else KeptVersionChecks.Stage(f,Tag);
        return f;
    }

    static void Cuts(string root,bool small = false) {
        int back = 0, forth = 0;
        for (int step = 0; ; step++) {
            var f = Staged(Path.Combine(root,step.ToString()),small);
            try {
                if (!CutAt(step,() => Updater.Apply(f.Store.Ready(Tag),f.Store))) { Need(f.Holds(f.New) && f.Store.Load().state == "applied","an update not cut"); break; }
                if (Restarted(f,"cut before step " + step) == Newer) forth++; else back++;
            } finally { f.Restore(); }
        }
        Need(back > 5,"only " + back + " cuts tried");
        Console.WriteLine(Suite + ": an update " + (small ? "from a small archive " : "") + "cut before each of its " + (back + forth) + " steps, a launcher always there, " + back + " undone and " + forth + " completed at the next start");
    }
    static void Undone(string root) {
        int back = 0, forth = 0;
        for (int step = 0; ; step++) {
            var f = Staged(Path.Combine(root,step.ToString()));
            try {
                Updater.Apply(f.Store.Ready(Tag),f.Store);
                var r = f.Store.Load();
                if (!CutAt(step,() => Updater.Rollback(r,f.Store,"exited"))) { Need(f.Holds(f.Old) && Bare(f) && f.Store.Load().reason == "exited","a rollback not cut"); break; }
                if (Restarted(f,"rollback cut before step " + step) == Newer) forth++; else back++;
            } finally { f.Restore(); }
        }
        Need(back > 5,"only " + back + " rollback cuts tried");
        Console.WriteLine(Suite + ": a rollback cut before each of its " + (back + forth) + " steps ends whole too");
    }

    static bool FormerApply(UpdateRecord r,UpdateStore store,int stop) {
        var files = UpdateManifest.Open(File.ReadAllText(Path.Combine(store.Folder(r.tag),KeptVersion.StagedName)),Newer).files.Select(f => UpdateManifest.Local(f.path))
            .Where(f => File.Exists(Path.Combine(r.staged,f))).OrderBy(f => f.Contains("\\") ? 1 : 0).ThenBy(f => f,StringComparer.OrdinalIgnoreCase).ToList();
        r.replaced = files.Where(f => File.Exists(Path.Combine(r.install,f))).ToList();
        r.added = files.Except(r.replaced).ToList();
        r.state = "applying"; store.Save(r);
        int step = 0;
        foreach (string f in r.replaced.Concat(r.removed)) {
            if (step++ == stop) return true;
            Directory.CreateDirectory(Path.GetDirectoryName(Path.Combine(r.backup,f)));
            File.Move(Path.Combine(r.install,f),Path.Combine(r.backup,f));
        }
        foreach (string f in files) {
            string text = File.ReadAllText(Path.Combine(r.staged,f));
            if (step++ == stop) { File.WriteAllText(Path.Combine(r.install,f),text.Substring(0,text.Length / 2)); return true; }
            Directory.CreateDirectory(Path.GetDirectoryName(Path.Combine(r.install,f)));
            File.WriteAllText(Path.Combine(r.install,f),text);
        }
        r.state = "applied"; store.Save(r);
        return false;
    }
    static void Former(string root) {
        int none = 0, tried = 0;
        for (int stop = 0; ; stop++) {
            var f = Staged(Path.Combine(root,stop.ToString()));
            try {
                if (!FormerApply(f.Store.Ready(Tag),f.Store,stop)) break;
                if (Side(Path.Combine(f.Install,ProductNames.Launcher)) == "missing" || Side(Path.Combine(f.Install,ProductNames.Launcher)) == "torn"
                    || Side(Path.Combine(f.Install,ProductNames.Desktop)) == "missing" || Side(Path.Combine(f.Install,ProductNames.Desktop)) == "torn") { none++; continue; }
                Restarted(f,"cut in version 1.2.8's own order at step " + stop);
                tried++;
            } finally { f.Restore(); }
        }
        Need(tried > 2 && none > 3,tried + " cuts repaired and " + none + " without a launcher in version 1.2.8's order");
        Console.WriteLine(Suite + ": an update cut while version 1.2.8 applied it repaired at the next start, " + tried + " cuts, " + none + " more left it no launcher");
    }

    static void Dropped(string root) {
        var f = Staged(Path.Combine(root,"a"));
        try {
            CutAt(3,() => Updater.Apply(f.Store.Ready(Tag),f.Store));
            foreach (var pair in f.Old.Files) File.WriteAllText(Path.Combine(f.Install,UpdateManifest.Local(pair.Key)),"installed since " + pair.Key);
            var before = Directory.GetFiles(f.Install,"*").Concat(Directory.GetFiles(Path.Combine(f.Install,"native"))).ToDictionary(x => x,File.ReadAllText);
            Need(!Updater.RecoverIfInterrupted(f.Store,"5.5.5") && f.Store.Load().state == "done","an update cut short, then another version installed");
            Need(before.All(x => File.ReadAllText(x.Key) == x.Value) && Bare(f),"files of the version installed since changed");
            Console.WriteLine(Suite + ": a cut update dropped once another version is installed over it, nothing touched");
        } finally { f.Restore(); }
    }

    static void Emptied(string root) {
        foreach (int step in new[]{ 5,Int32.MaxValue }) {
            var f = Staged(Path.Combine(root,step.ToString()));
            try {
                var r = f.Store.Ready(Tag);
                CutAt(step,() => Updater.Apply(r,f.Store));
                r.state = "applying"; f.Store.Save(r);
                Files.RemoveTree(f.Store.Folder(Tag));
                string opening = Opening(f,"a download emptied");
                bool undone = Updater.RecoverIfInterrupted(f.Store,opening,true);
                Need(undone && f.Holds(f.Old) && Bare(f) && f.Store.Load().state == "rolledback" && Updater.PutBack(f.Store,opening) == (opening == Newer),
                    "a cut update whose download was emptied since, " + opening + ": " + undone);
            } finally { f.Restore(); }
        }
        Console.WriteLine(Suite + ": a cut update undone from the installation alone once its download is gone");
    }

    static void Switched(string root) {
        int back = 0, forth = 0;
        for (int step = 0; ; step++) {
            var f = KeptVersionChecks.Prepare(Path.Combine(root,step.ToString()),Suite);
            try {
                var plan = VersionSwitch.Plan(f.Store,KeptVersion.Find(f.Install,Newer),Newer);
                bool cut = CutAt(step,() => VersionSwitch.Run(f.Store,plan.target,0,folder => { VersionSwitch.Confirm(f.Store,f.Current); return Quiet(f,"exit 0"); },TimeSpan.FromSeconds(20)));
                if (!cut) { Need(f.Holds(f.Old),"a switch not cut"); break; }
                var r = VersionSwitch.Load(f.Store);
                string at = "a switch cut before step " + step, opening = Opening(f,at);
                Need(VersionSwitch.AtWork(f.Store,opening) == false,at + ": this test taken for the helper");
                r.helper = 0;
                File.WriteAllText(Path.Combine(f.Store.Root,VersionSwitch.JournalName),Files.Json.Serialize(r));
                VersionSwitch.Recover(f.Store,opening);
                VersionSwitch.Confirm(f.Store,opening);
                if (opening == Newer) back++; else forth++;
                Need(f.Holds(opening == Newer ? f.New : f.Old) && !VersionSwitch.Underway(f.Store),at + ": files of both versions left, " + VersionSwitch.Load(f.Store).state);
                var other = KeptVersion.Find(f.Install,opening);
                Need(other != null && KeptVersion.Verify(other,f.Install,opening) != null,at + ": the other version lost");
            } finally { f.Restore(); }
        }
        Need(back > 5,"only " + back + " switch cuts tried");
        Console.WriteLine(Suite + ": a change of version cut before each of its " + (back + forth) + " steps, a launcher always there and both versions whole at the next start");
    }

    static Process Quiet(KeptVersionChecks.Fixture f,string args) { return f.Run("/c " + args); }
    static void Damaged(string root) {
        Updater.HeldSeconds = 1;
        foreach (string how in new[]{"staged file gone","staged file altered","list gone","installed file gone"}) {
            var f = Staged(Path.Combine(root,how.Replace(' ','-')));
            try {
                var r = f.Store.Load();
                r.replaced = f.New.Files.Keys.Where(k => k != "shared.dll" && k != "added.txt").Select(UpdateManifest.Local).ToList(); r.added = new List<string>{"added.txt"};
                f.Store.Save(r);
                string engine = Path.Combine(r.staged,"native","coroq-engine.exe"), list = Path.Combine(f.Store.Folder(Tag),KeptVersion.StagedName);
                if (how == "staged file gone") File.Delete(engine);
                else if (how == "staged file altered") File.WriteAllText(engine,new string('x',(int)new FileInfo(engine).Length));
                else if (how == "list gone") File.Delete(list);
                else File.Delete(Path.Combine(f.Install,"shared.dll"));
                int starts = 0;
                string outcome = Updater.Run(f.Store,Tag,0,folder => { starts++; return Quiet(f,"exit 0"); },TimeSpan.FromSeconds(5));
                var after = f.Store.Load();
                if (how == "installed file gone") File.WriteAllText(Path.Combine(f.Install,"shared.dll"),f.Old.Files["shared.dll"]);
                Need(outcome == "untouched" && starts == 1 && after.state == "rolledback" && after.reason == "damaged" && after.helper == 0 && f.Holds(f.Old) && Bare(f),
                    how + ": " + outcome + " " + after.state + " " + after.reason + " " + starts);
            } finally { f.Restore(); }
        }
        Console.WriteLine(Suite + ": a staged file gone or altered, its list gone, an installed file gone: nothing installed, the launcher started again");
    }

    static void Refused(string root) {
        Updater.HeldSeconds = 1;
        var f = Staged(root);
        try {
            int starts = 0;
            Func<string> go = () => { starts = 0; return Updater.Run(f.Store,Tag,0,folder => { starts++; return Quiet(f,"exit 0"); },TimeSpan.FromSeconds(5)); };
            Updater.FreeSpace = folder => 10L << 20;
            string outcome = go();
            var r = f.Store.Load();
            Need(outcome == "untouched" && starts == 1 && r.state == "staged" && r.reason.StartsWith("room:",StringComparison.Ordinal) && r.reason.EndsWith("|10",StringComparison.Ordinal) && f.Store.Ready(Tag) != null
                && f.Holds(f.Old) && Bare(f),"no room: " + outcome + " " + r.state + " " + r.reason);
            Updater.FreeSpace = FormerFolders.Free;
            foreach (string held in new[]{ ProductNames.Desktop,Path.Combine("native","coroq-engine.exe") }) {
                using (new FileStream(Path.Combine(f.Install,held),FileMode.Open,FileAccess.Read,FileShare.Read)) outcome = go();
                r = f.Store.Load();
                Need(outcome == "untouched" && starts == 1 && r.state == "staged" && r.reason == "locked:" + held && f.Store.Ready(Tag) != null && f.Holds(f.Old) && Bare(f),
                    held + " in use: " + outcome + " " + r.state + " " + r.reason);
            }
            Updater.LockedRetries = 2;
            using (new FileStream(Path.Combine(f.Install,"old.txt"),FileMode.Open,FileAccess.Read,FileShare.Read)) outcome = go();
            r = f.Store.Load();
            Need(outcome == "rolledback" && starts == 1 && r.reason == "locked:old.txt" && f.Holds(f.Old) && Bare(f),"a file held during the swap: " + outcome + " " + r.reason);
            Console.WriteLine(Suite + ": no room, the launcher or the game's engine in use: nothing touched and still ready; a file held during the swap: undone");
        } finally { f.Restore(); }
    }

    static Task Holds(string file,int milliseconds) {
        var held = new FileStream(file,FileMode.Open,FileAccess.Read,FileShare.ReadWrite);
        return Task.Run(delegate { using (held) Thread.Sleep(milliseconds); });
    }
    static void Held(string root,int retries) {
        Updater.HeldSeconds = 1; Updater.LockedRetries = retries; Updater.Settle = TimeSpan.Zero;
        var f = Staged(Path.Combine(root,"install"));
        try {
            Task holder = Holds(f.Store.Journal,1600), second = null;
            string outcome = Updater.Run(f.Store,Tag,0,folder => {
                second = Holds(f.Store.Journal,1600);
                Updater.Confirm(f.Store,Newer);
                return Quiet(f,"exit 0");
            },TimeSpan.FromSeconds(20));
            holder.Wait(); second.Wait();
            Need(outcome == "confirmed" && f.Store.Load().state == "done" && f.Holds(f.New) && Bare(f),"a journal held for 1.6 s, at the start then when the new version opens: " + outcome + " " + f.Store.Load().state);
        } finally { f.Restore(); }
        f = Staged(Path.Combine(root,"always"));
        try {
            Updater.LockedRetries = 2;
            int starts = 0;
            string outcome;
            using (new FileStream(f.Store.Journal,FileMode.Open,FileAccess.Read,FileShare.ReadWrite))
                outcome = Updater.Run(f.Store,Tag,0,folder => { starts++; return Quiet(f,"exit 0"); },TimeSpan.FromSeconds(5));
            Need(outcome == "untouched" && starts == 1 && f.Store.Ready(Tag) != null && f.Holds(f.Old) && Bare(f),"a journal never let go: " + outcome + " " + starts);
        } finally { f.Restore(); Updater.LockedRetries = retries; }
        Console.WriteLine(Suite + ": the journal held by another program for more than a second: the update installed and confirmed; never let go: nothing touched and still ready");
    }

    static void Opened(string root) {
        Updater.HeldSeconds = 1; Updater.Settle = TimeSpan.FromSeconds(60);
        var f = Staged(Path.Combine(root,"dies"));
        try {
            int starts = 0;
            string outcome = Updater.Run(f.Store,Tag,0,folder => { if (++starts == 1) { var r = f.Store.Load(); r.state = "confirmed"; f.Store.Save(r); } return Quiet(f,starts == 1 ? "ping -n 2 127.0.0.1 >nul & exit 3" : "exit 0"); },TimeSpan.FromSeconds(60));
            Need(outcome == "rolledback" && starts == 2 && f.Store.Load().reason == "exited" && f.Holds(f.Old) && Bare(f),"a launcher that opens then crashes: " + outcome + " " + starts);
        } finally { f.Restore(); }
        f = Staged(Path.Combine(root,"alone"));
        try {
            Updater.Apply(f.Store.Ready(Tag),f.Store);
            Need(!Updater.RecoverIfInterrupted(f.Store,Newer) && !Updater.RecoverIfInterrupted(f.Store,Newer) && !Updater.RecoverIfInterrupted(f.Store,Newer,true)
                && !Updater.RecoverIfInterrupted(f.Store,Newer) && f.Store.Load().state == "applied","an update waiting for its window");
            Updater.Confirm(f.Store,Newer);
            Need(f.Store.Load().state == "done" && f.Holds(f.New) && Bare(f) && KeptVersion.Find(f.Install,Newer) != null && !StoreClean.Updating(f.Updates),
                "an update whose helper is gone, confirmed and not finished: " + f.Store.Load().state);
        } finally { f.Restore(); }
        f = Staged(Path.Combine(root,"never"));
        try {
            Updater.Apply(f.Store.Ready(Tag),f.Store);
            bool first = Updater.RecoverIfInterrupted(f.Store,Newer,true), second = Updater.RecoverIfInterrupted(f.Store,Newer,true);
            Need(!first && second && f.Holds(f.Old) && f.Store.Load().reason == "exited" && Updater.PutBack(f.Store,Newer),"a launcher that never shows its window, its helper gone: " + first + " " + second);
        } finally { f.Restore(); }
        Console.WriteLine(Suite + ": a launcher that opens then crashes undone; a helper gone after the swap, the update finished by the launcher or undone at its second start without a window");
    }

    static void Helpers(string root) {
        var f = Staged(root);
        try {
            Directory.CreateDirectory(f.Store.Helper);
            string helper = Path.Combine(f.Store.Helper,ProductNames.Desktop);
            File.Copy(Path.Combine(Environment.SystemDirectory,"cmd.exe"),helper,true);
            using (var alive = Process.Start(new ProcessStartInfo(helper,"/c ping -n 6 127.0.0.1 >nul") { UseShellExecute = false, CreateNoWindow = true }))
            using (var me = Process.GetCurrentProcess()) {
                var r = f.Store.Load();
                r.helper = me.Id; f.Store.Save(r);
                Need(!Updater.AtWork(f.Store,f.Current),"another program under the helper's old number taken for it");
                r.helper = alive.Id; f.Store.Save(r);
                Need(Updater.AtWork(f.Store,f.Current),"a helper at work not seen");
                r.state = "applying"; f.Store.Save(r);
                Need(Updater.AtWork(f.Store,f.Current) && !Updater.RecoverIfInterrupted(f.Store,f.Current),"an update under way undone under its helper");
                r.state = "applied"; f.Store.Save(r);
                Need(!Updater.AtWork(f.Store,Newer) && Updater.AtWork(f.Store,f.Current),"the launcher its helper starts held back, or the old one let in");
                Need(Updater.Awaited(f.Store,Newer) && !Updater.Awaited(f.Store,f.Current),"the start its helper waits for not known");
                Updater.Confirm(f.Store,Newer);
                Need(f.Store.Load().state == "confirmed" && !Updater.Awaited(f.Store,Newer),"an update finished under its helper, or its start still awaited");
                File.WriteAllText(Path.Combine(f.Store.Root,VersionSwitch.JournalName),Files.Json.Serialize(new SwitchRecord { format = 1, install = f.Install, target = f.Current, from = Newer,
                    state = "switched", helper = alive.Id, incoming = new List<string>(), outgoing = new List<string>() }));
                Need(Updater.Awaited(f.Store,f.Current) && !Updater.Awaited(f.Store,Newer),"the start a version change waits for not known");
                File.Delete(Path.Combine(f.Store.Root,VersionSwitch.JournalName));
                alive.WaitForExit(20000);
                Need(!Updater.AtWork(f.Store,f.Current),"a helper gone still seen");
            }
            Console.WriteLine(Suite + ": a launcher started while the helper works leaves it alone; the start it waits for known; a number taken by another program is not the helper");
        } finally { f.Restore(); }
    }
}
}
