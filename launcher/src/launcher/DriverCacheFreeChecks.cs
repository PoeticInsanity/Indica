// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void DriverCacheFreeChecks(string root,string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("driverCacheFree: " + what); };
        UiContext();
        string folder = Path.Combine(root,"dxcache-free"); Directory.CreateDirectory(folder);
        const string big = "0002a91c415ef499.nvph", mapped = "0002a91cbbbbbbbb.nvph", held = "0002a91ccccccccc.nvph", notDue = "0002a91cdddddddd.nvph";
        var foreign = new[]{ "f4eb0000_ven_10de.dxcache-shm", "other.nvph", "other.nvph.old", big + ".old.bak", big + ".old1", big + ".old100" };
        Action<string,int> put = (name,bytes) => File.WriteAllBytes(Path.Combine(folder,name),new byte[bytes]);
        Func<string,bool> there = name => File.Exists(Path.Combine(folder,name));
        put(big,4096); put(mapped,2048); put(held,1024); put(notDue,512);
        foreach (string name in foreign) put(name,100);
        Func<string> log = () => { string path = Path.Combine(home,"launcher.log"); return File.Exists(path) ? File.ReadAllText(path) : ""; };
        try {
            EnginePidsProbe = () => new int[0];
            var p = new Preferences { onboarded = true, language = "en" };
            p.driverCacheFiles = new List<string>{ big, mapped, held };
            var shell = new Shell(home,p,false);
            DriverCache.DeleteProbe = path => { if (Path.GetFileName(path) == mapped) throw new IOException("The requested operation cannot be performed on a file with a user-mapped section open."); };
            List<string> done;
            using (new FileStream(Path.Combine(folder,held),FileMode.Open,FileAccess.Read,FileShare.None)) done = shell.DriverCacheTidy(true,folder);
            need(done.Contains(big) && done.Contains(mapped) && !done.Contains(held),"the files freed: " + String.Join(", ",done));
            need(!there(big) && !there(big + ".old"),"the driver's file not deleted (or kept as .old)");
            need(!there(mapped) && there(mapped + ".old") && p.driverCacheAside != null && p.driverCacheAside.ContainsKey(mapped + ".old"),"a file Windows will not delete: not renamed, or not noted");
            need(there(held) && !there(held + ".old"),"a file held whole: touched");
            need(there(notDue) && foreign.All(there),"another file of the folder touched");
            string said = log();
            need(said.Contains("Driver cache: " + big + " (0 MB, 4096 bytes) deleted") && said.Contains("Driver cache: 4096 bytes (0 MB) given back"),"the bytes given back not said: " + said);
            need(said.Contains(mapped + " renamed " + mapped + ".old") && said.Contains("deleted at the next start"),"the renamed file not said");
            DriverCache.DeleteProbe = null;
            put(big + ".old2",300);
            File.SetLastWriteTimeUtc(Path.Combine(folder,big + ".old2"),DateTime.UtcNow.AddDays(-2));
            EnginePidsProbe = () => new[]{ 4242 };
            shell.DriverCachePrune(folder);
            need(there(mapped + ".old") && there(big + ".old2"),"deleted while an engine runs");
            EnginePidsProbe = () => new int[0];
            put(held + ".old",700);
            using (new FileStream(Path.Combine(folder,held + ".old"),FileMode.Open,FileAccess.Read,FileShare.None)) shell.DriverCachePrune(folder);
            need(!there(mapped + ".old") && !there(big + ".old2"),"the files set aside not deleted at the next start");
            need(there(held + ".old"),"a file set aside held at the start: not kept for later");
            need(there(held) && there(notDue) && foreign.All(there),"another file of the folder touched at the start");
            need(!p.driverCacheAside.ContainsKey(mapped + ".old"),"the note of a deleted file kept");
            need(log().Contains("Driver cache: 2 file(s) set aside before deleted, 2348 bytes (0 MB) given back"),"the start's bytes given back not said: " + log());
            shell.DriverCachePrune(folder);
            need(!there(held + ".old") && there(held) && foreign.All(there),"the file once held not deleted at the next start");
            var row = new System.Windows.Controls.StackPanel(); shell.DriverCacheRow(row);
            foreach (bool runs in new[]{ true,false }) {
                EngineRunningProbe = () => runs;
                shell.toastHost.Children.Clear(); shell.overlay.Children.Clear();
                Push(LogicalAll<System.Windows.Controls.Button>(row).Single());
                need(LogicalTexts(shell.toastHost).Contains(shell.T("savesHeld")) == runs && (shell.overlay.Children.Count == 0) == runs,
                    "clearing by hand while " + (runs ? "an engine" : "nothing") + " runs: " + String.Join(" | ",LogicalTexts(shell.toastHost)));
            }

            Func<Shell,int> told = s => LogicalTexts(s.toastHost).Count(t => t == s.T("driverCacheEmptied"));
            need(p.driverCacheEmptied && told(shell) == 0,"emptied by the player: noted for the next benchmark, not told twice");
            shell.DriverCacheFilled();
            need(!p.driverCacheEmptied,"a game or a preparation filled it again: no longer noted");

            const string one = "00000000000000e1.nvph", two = "00000000000000e2.nvph";
            var q = new Preferences { onboarded = true, language = "en" };
            var keyed = new Shell(home,q,false);
            string first = keyed.build.cache_digest;
            need(first != null && q.driverCacheKey == first,"the first key met not recorded");
            var game = new GameEntry { title = "Stand-in", path = Path.Combine(root,"stand-in.exe"), preload = true };
            q.library.Add(game); q.driverCacheFiles = new List<string>{ one, two };
            Action fill = () => { put(one,4096); put(two,2048); };
            Func<string,int> start = key => { keyed.build.cache_digest = key; return keyed.DriverCacheNewKey(folder).Count; };
            fill();
            need(start(first) == 0 && there(one) && there(two),"the same key: the driver's files touched");
            need(!q.driverCacheEmptied && told(keyed) == 0,"nothing emptied: nothing said");
            need(start("k2") == 2 && !there(one) && !there(two) && q.driverCacheKey == "k2" && there(held) && there(notDue),"another key: the driver's files not given back");
            keyed.SayDriverCache(); keyed.SayDriverCache();
            need(q.driverCacheEmptied && told(keyed) == 1,"emptied under a new key: said once (" + told(keyed) + ")");
            fill();
            need(start("k2") == 0 && there(one) && there(two),"filled again by the preparation: deleted at the next start");
            need(start(null) == 0 && there(one) && q.driverCacheKey == "k2","a version without a key: something deleted");
            EnginePidsProbe = () => new[]{ 4242 };
            need(start("k3") == 0 && there(one) && q.driverCacheKey == "k3","another key while an engine runs: its files deleted");
            EnginePidsProbe = () => new int[0];
            need(start("k3") == 0 && there(one),"a key met while an engine ran: the files deleted later, once filled again");
            game.preload = false;
            need(start("k4") == 0 && there(one) && q.driverCacheKey == "k4","no game prepared ahead: nothing would fill the files again, deleted");
            game.preload = true; q.driverCacheKey = null;
            need(start("k5") == 0 && there(one) && q.driverCacheKey == "k5","from a version without a key: the files deleted");
            keyed.build.cache_digests = ByMaker("k5","a1","i1");
            need(start("every") == 0 && there(one) && there(two) && q.driverCacheKey == "k5","a fix for the cards of other makers: the NVIDIA driver's files deleted");
            keyed.build.cache_digests = ByMaker("k6","a1","i1");
            need(start("every") == 2 && !there(one) && !there(two) && q.driverCacheKey == "k6","another key for NVIDIA cards: the driver's files not given back");
        } finally { DriverCache.DeleteProbe = null; EnginePidsProbe = null; EngineRunningProbe = null; }
        Console.WriteLine("driverCacheFree: the driver's files deleted, the bytes given back said; renamed when Windows holds them, deleted at the next start; given back once under a new key, when a preparation fills them again; nothing else of the folder");
    }
}
}
