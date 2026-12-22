// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void SavesMissedChecks(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("savesMissed: " + what); };
        UiContext();
        string data = Directory.CreateDirectory(Path.Combine(root,"data")).FullName, history = Path.Combine(root,"history"), copies = Path.Combine(root,"copies"), blocked = Path.Combine(root,"blocked");
        File.WriteAllText(Path.Combine(data,"slot"),"a save"); File.WriteAllText(blocked,"a file where a folder should be");
        var prefs = new Preferences { data = data };
        var missed = new Dictionary<string,Exception>();
        foreach (int code in new[]{ 0, SessionEnd.RestartCode, 2 }) {
            missed.Clear();
            bool played = false;
            int status = Session.Run(prefs,Path.Combine(blocked,"history"),"build",true,delegate { played = true; return code; },(copy,e) => missed.Add(copy,e));
            need(played && status == code && missed.Keys.SequenceEqual(code == 2 ? new[]{"beforeLaunch"} : new[]{"beforeLaunch","afterExit"}),"exit " + code + ": " + played + ", " + status + ", " + String.Join(",",missed.Keys));
        }
        need(Session.Run(prefs,Path.Combine(blocked,"history"),"build",true,delegate { return 0; }) == 0,"nobody listens");
        try { Session.Run(prefs,history,"build",true,delegate { throw new Problem("engineStartFailed","engine","no"); },(copy,e) => missed.Add(copy,e)); need(false,"a start that fails is hidden"); }
        catch (Problem p) { need(p.Message == "engineStartFailed","the start's own failure: " + p.Message); }

        missed.Clear(); prefs.saveCopy = Path.Combine(blocked,"copies"); File.WriteAllText(Path.Combine(data,"slot"),"played");
        need(Session.Run(prefs,history,"build",true,delegate { File.WriteAllText(Path.Combine(data,"slot"),"played on"); return SessionEnd.RestartCode; },(copy,e) => missed.Add(copy,e)) == SessionEnd.RestartCode
            && missed.Keys.SequenceEqual(new[]{"saveCopy"}) && Archives.History(history).Count > 0,"a folder that cannot be written: " + String.Join(",",missed.Keys));
        string last = Archives.History(history)[0].Path;
        for (int n = 0; n < SaveCopy.Kept; n++) File.SetLastWriteTimeUtc(SaveCopy.Put(last,copies),DateTime.UtcNow.AddHours(n - 100));
        string oldest = Directory.GetFiles(copies).OrderBy(f => File.GetLastWriteTimeUtc(f)).First();
        using (new FileStream(oldest,FileMode.Open,FileAccess.Read,FileShare.Read)) {
            string made = SaveCopy.Put(last,copies);
            need(made != null && File.Exists(made) && File.Exists(oldest),"an old copy held by another program");
        }
        SaveCopy.Put(last,copies);
        need(Directory.GetFiles(copies).Length == SaveCopy.Kept && !File.Exists(oldest),"the newest copies kept: " + Directory.GetFiles(copies).Length);

        bool still = Motion.Still; Motion.Still = true;
        try {
            foreach (string code in Locale.Codes) {
                string home = Directory.CreateDirectory(Path.Combine(root,code)).FullName;
                var shell = new Shell(home,new Preferences { onboarded = true, language = code, data = data, cache = Path.Combine(root,"cache-" + code), lastVersion = Product.Version, whatsNewSeen = Product.Version },false);
                shell.SayMissedCopies(new Dictionary<string,Exception>());
                need(shell.toastHost.Children.Count == 0,code + ": every copy made, something said");
                try { shell.TakeSaveCopy(Path.Combine(blocked,"copies")); need(false,code + ": a folder that cannot be written is taken"); }
                catch (Problem p) { need(p.Message == "destinationUnwritable" && shell.prefs.saveCopy == null,code + ": " + p.Message); }
                shell.TakeSaveCopy(copies);
                need(shell.prefs.saveCopy == copies && Directory.GetFiles(copies).Length == SaveCopy.Kept,code + ": the folder tested leaves nothing in it");
                shell.SayMissedCopies(missed);
                var said = LogicalTexts(shell.toastHost).ToList();
                need(said.Contains(shell.T("savesNotCopied")) && said.Any(t => t.Contains("copies") && !t.Contains("{")) && !said.Any(t => t.Contains(shell.T("failed"))),code + ": " + String.Join("|",said));
                shell.SayMissedCopies(new Dictionary<string,Exception> { {"beforeLaunch",new IOException("There is not enough space on the disk.")}, {"afterExit",new IOException("There is not enough space on the disk.")} });
                PumpUntil(() => shell.toastHost.Children.Count == 1,5000,code + ": one notice after the last session");
                need(LogicalTexts(shell.toastHost).Contains("There is not enough space on the disk"),code + ": the reason once: " + String.Join("|",LogicalTexts(shell.toastHost)));
            }
        } finally { Motion.Still = still; }
        Console.WriteLine("savesMissed: a copy of the saves that fails never stops a game nor a restart, and is said once after it in " + Locale.Codes.Length + " languages; the folder of the copies is tested when it is chosen");
    }
}
}
