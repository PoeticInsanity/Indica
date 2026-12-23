// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;

namespace Coroq {
internal static class LinkedProfileChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("linkedProfile: " + what); }
    static string Refused(Action act) {
        try { act(); return null; }
        catch (Problem e) { return e.FolderReason ?? e.Message; }
    }

    internal static void Run(string root) {
        const string profile = "COROQ_PROFILE_DIR";
        string before = Environment.GetEnvironmentVariable(profile), flag = Environment.GetEnvironmentVariable(FolderPath.Switch);
        string moved = Directory.CreateDirectory(Path.Combine(root,"Moved")).FullName, users = Path.Combine(root,"Users"), other = Path.Combine(root,"Other"), second = Path.Combine(moved,"Léa"), updates = null;
        Need(CliPromiseChecks.Junction(users,moved) && CliPromiseChecks.Junction(other,moved),"no folder link made");
        try {
            Environment.SetEnvironmentVariable(profile,Path.Combine(users,"Zoé"));
            string refused, home = App.Home(Path.Combine(Product.Roaming,"Coroq"),out refused);
            Need(refused == null && home == Path.Combine(moved,"Zoé","Roaming","Coroq"),"the settings in " + home + ", refused: " + refused);
            var opened = Preferences.Load(home);
            Need(Files.Within(opened.ActiveData,moved) && Files.Within(opened.ActiveCache,moved),"the saves or the shaders elsewhere than the profile");
            Need(CliPromiseChecks.Junction(second,Directory.CreateDirectory(Path.Combine(root,"Second")).FullName),"no second folder link made");
            Environment.SetEnvironmentVariable(profile,Path.Combine(users,"Léa"));
            home = App.Home(Path.Combine(Product.Roaming,"Coroq"),out refused);
            Need(refused == null && home == Path.Combine(root,"Second","Roaming","Coroq"),"behind two links, the settings in " + home + ", refused: " + refused);
            Environment.SetEnvironmentVariable(profile,Path.Combine(users,"Zoé"));

            string install = Directory.CreateDirectory(Path.Combine(Product.Local,"Programs","Coroq")).FullName;
            updates = Path.Combine(Product.Local,"Coroq","updates");
            var store = new UpdateStore(updates,install);
            var record = new UpdateRecord { tag = "v9.9.9", from = "9.9.8", install = install, staged = Path.Combine(store.Folder("v9.9.9"),"staged"),
                backup = Path.Combine(install,".coroq-backup-9.9.8"), state = "staged" };
            string said = Refused(() => store.Begin(record.tag));
            Need(said == null,"an update cannot begin: " + said);
            Directory.CreateDirectory(record.staged);
            said = Refused(() => store.Publish(record));
            Need(said == null,"an update cannot be made ready: " + said);
            var found = store.Load();
            Need(found != null && found.tag == record.tag && found.state == "staged","the update made ready is not found again");

            Environment.SetEnvironmentVariable(FolderPath.Switch,"0");
            Need(Refused(() => store.Begin(record.tag)) == "unsafePath",FolderPath.Switch + "=0 follows the link");
            Environment.SetEnvironmentVariable(FolderPath.Switch,flag);

            Need(Refused(() => Files.NoLinks(Path.Combine(other,"Zoé"))) == "unsafePath","a link that leads to no folder of Coroq is followed");
            Directory.Delete(updates,true);
            Need(CliPromiseChecks.Junction(updates,moved),"no folder link made in Coroq's folder");
            Need(Refused(() => store.Begin(record.tag)) == "unsafePath","a link inside Coroq's own folder is followed");
        } finally {
            Environment.SetEnvironmentVariable(profile,before);
            Environment.SetEnvironmentVariable(FolderPath.Switch,flag);
            foreach (string link in new[]{ updates,second,users,other })
                if (link != null && Directory.Exists(link) && (File.GetAttributes(link) & FileAttributes.ReparsePoint) != 0) Directory.Delete(link);
        }
        LinkedInstall(root);
        Console.WriteLine("linkedProfile: settings, saves and updates behind a moved profile, updates of a program behind a link, room of the real drive; a link elsewhere or inside Coroq's folder refused");
    }

    static void LinkedInstall(string root) {
        const string profile = "COROQ_PROFILE_DIR";
        string before = Environment.GetEnvironmentVariable(profile), known = FolderPath.Install;
        string real = Directory.CreateDirectory(Path.Combine(root,"Real")).FullName, games = Path.Combine(root,"Games"), far = Path.Combine(root,"Far");
        Need(CliPromiseChecks.Junction(games,real) && CliPromiseChecks.Junction(far,Product.Base.TrimEnd('\\')),"no folder link made for the program");
        try {
            string there = Path.Combine(far,"not","yet"), drive = Path.GetPathRoot(Product.Base).TrimEnd('\\');
            Need(Files.Names.Equals(FormerFolders.Drive(there),drive),"behind the link, drive " + FormerFolders.Drive(there) + " named for " + drive);
            Need(Math.Abs(FormerFolders.Free(there) - FormerFolders.Free(Product.Base)) < 1L << 30,"the room of another drive measured behind the link");
            Need(FormerFolders.SameDisk(far,Product.Base) && FormerFolders.Drive("?") == "" && FormerFolders.Free("?") == -1,"drives compared");

            Environment.SetEnvironmentVariable(profile,Path.Combine(root,"Plain"));
            string install = Directory.CreateDirectory(Path.Combine(games,"Coroq")).FullName;
            FolderPath.Install = install;
            var store = new UpdateStore(Updater.Root,install);
            var record = new UpdateRecord { tag = "v9.9.9", from = "9.9.8", install = install, staged = Path.Combine(store.Folder("v9.9.9"),"staged"),
                backup = Path.Combine(install,".coroq-backup-9.9.8"), state = "staged" };
            Directory.CreateDirectory(record.staged);
            string said = Refused(() => { store.Begin(record.tag); store.Publish(record); });
            Need(said == null,"an update cannot be made ready for a program behind a link: " + said);
            Directory.CreateDirectory(store.Helper);
            string helper = Path.Combine(store.Helper,ProductNames.Desktop);
            File.Copy(System.Diagnostics.Process.GetCurrentProcess().MainModule.FileName,helper,true);
            var start = new System.Diagnostics.ProcessStartInfo(helper,"--apply-update \"" + install + "\" 0 " + record.tag) { UseShellExecute = false, CreateNoWindow = true, WorkingDirectory = store.Helper };
            using (var p = System.Diagnostics.Process.Start(start)) Need(p.WaitForExit(60000),"the update's helper did not end");
            var after = store.Load();
            Need(after != null && after.reason == "damaged","the update's helper did not take up the update: " + (after == null ? "no record" : after.state + " " + after.reason));

            string engine = Path.Combine(install,Product.EngineNames[0]);
            File.Copy(helper,engine);
            using (var p = System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(engine,"--stand-in-engine stay") { UseShellExecute = false, CreateNoWindow = true }))
                try {
                    ProcessTree.StopFile(engine,10000);
                    Need(p.HasExited,"a program that runs behind the link is not known by its path");
                } finally { if (!p.HasExited) p.Kill(); }
        } finally {
            Environment.SetEnvironmentVariable(profile,before);
            FolderPath.Install = known;
            foreach (string link in new[]{ games,far }) if (Directory.Exists(link)) Directory.Delete(link);
        }
    }
}
}
