// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void DriverWorkChecks(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("driverWork: " + what); };
        const string first = "coroq-state driver-work 5948 640 890000 43217 3830 608040", second = "coroq-state driver-work 9783 13 900 120 9 700";
        const string said = "640 of 5948 prepared shaders took the driver 100 ms or more, as if it made them again (890.0 s in all, 43.2 s the longest); "
            + "3830 made without being prepared (608.0 s)";
        need(DriverWork.Read(first).Said == said,"the engine's line in words: " + DriverWork.Read(first).Said);
        foreach (string other in new[]{ null, "", "coroq-state driver-work", "coroq-state driver-work 1 2 3 4 5", "coroq-state driver-work 1 2 3 4 5 x",
                "coroq-state driver-work 1 2 -3 4 5 6", "coroq-state driver-work 1 2 3 4 5 99999999999999", "coroq-state startup world", first.Substring(1) })
            need(DriverWork.Read(other) == null,"another line taken for it: " + other);
        need(DriverWork.Read(first + " 77").again == 640,"a line with more figures than these");
        var journal = new JournalSession();
        need(journal.DriverWork == null,"no figure before the engine gives one");
        journal.Push(second); journal.Push(first); journal.Push("coroq-state driver-work soon");
        need(journal.DriverWork.again == 640 && journal.Take().Count == 0,"the last figures kept, and no line of them in the journal");

        var files = new DriverFiles();
        const string begins = "2026-12-24T04:01:02.345678Z  INFO coroq::precompile: precompile: worker ", open = ": the files of the driver's own cache open in this process: ";
        need(files.Said == null && !files.Add("precompile: worker 0: 4 threads") && files.Add(begins + "0" + open + "a1b2.nvph 40 MB written") && files.Said == null,"no series but a Radeon's");
        foreach (string line in new[]{ "2" + open + "169bcb58.71efbc0e.0.parc 12 MB, 169bcb58.71efbc0e.4.parc 3 MB",
                "1" + open + "169bcb58.71efbc0e.0.parc 310 MB written, 169bcb58.71efbc0e.1.parc 20 MB, 169bcb58.a4a986a3.0.parc 2 MB written",
                "3" + open + "169bcb58.71efbc0e.4.parc 9 MB written, 169bcb58.71efbc0e.12.parc 1 MB written" }) need(files.Add(begins + line),line);
        need(files.Said == "program 1 writes series 0 (312 MB), program 2 writes none, program 3 writes series 4 (9 MB) and 12 (1 MB)","the series each program wrote: " + files.Said);
        var tally = new PrecompileReport(); var run = new WarmupProgress();
        tally.Add(begins + "0" + open + "169bcb58.71efbc0e.7.parc 5 MB written"); tally.Into(run);
        need(run.DriverFiles == "program 0 writes series 7 (5 MB)","kept with the preparation's figures: " + run.DriverFiles);

        UiContext();
        bool still = Motion.Still; Motion.Still = true;
        try {
            string home = Path.Combine(root,"driver-work"), log = Path.Combine(home,"launcher.log");
            Directory.CreateDirectory(home);
            var p = new Preferences { onboarded = true, language = "en", data = Path.Combine(root,"driver-work-data"), cache = Path.Combine(root,"driver-work-cache") };
            GameEntry g;
            var shell = AgentShell(home,home,p,out g);
            Action<string,string> play = (line,console) => {
                var it = new JournalSession();
                if (line != null) it.Push(line);
                shell.NoteDriverWork(g,console,it);
                shell.CountGame(g,console);
            };
            Func<string> last = () => File.Exists(log) ? File.ReadAllLines(log).Where(l => l.Contains(" since the preparation: ")).LastOrDefault() : null;
            Func<string> system = () => DiagnosticSystem.Describe(p,new Hardware(),new Product.Receipt(),new Locale("en"),false,new DiagnosticPrivacy(home,"SampleAccount","sample-host"));
            play(null,"series-x"); play("coroq-state driver-work 0 0 0 0 0 0","series-x");
            need(g.driverWork == null && last() == null && !system().Contains("Shaders, game"),"nothing noted for a session that read nothing");
            g.gamesSincePrep = 0; g.prepAt = 1000;
            play(first,"series-x");
            need(g.driverWork != null && g.driverWork.session == 1 && g.driverWork.Valid,"the first session noted");
            need(last() != null && last().EndsWith("Session 1 since the preparation: " + said,StringComparison.Ordinal),"its line in the launcher's log: " + last());
            string told = system().Split('\n').Select(l => l.Trim()).FirstOrDefault(l => l.StartsWith("Shaders, game 1: ",StringComparison.Ordinal));
            need(told != null && told.StartsWith("Shaders, game 1: Session 1 since the preparation: " + said + "; 20",StringComparison.Ordinal)
                && told.EndsWith(", series-x, version " + Product.Version + ", graphics driver unknown",StringComparison.Ordinal),"its sentence in the report: " + told);
            play(second,"series-x");
            need(g.driverWork.again == 640 && last().Contains("Session 2 since the preparation: 13 of 9783"),"a session with fewer leaves the first in the report: " + last());
            play("coroq-state driver-work 5948 641 890000 43217 3830 608040","series-x");
            need(g.driverWork.again == 641 && g.driverWork.session == 3,"a session with more takes its place");
            shell.SettingsSaved.GetAwaiter().GetResult();
            var read = Preferences.Load(home).library.Single();
            need(read.driverWork != null && read.driverWork.Said == g.driverWork.Said && read.driverWork.at == g.driverWork.at,"kept with the settings");
            g.gamesSincePrep = 0; g.prepAt = DateTimeOffset.UtcNow.ToUnixTimeSeconds() + 1;
            play(second,"series-x");
            need(g.driverWork.again == 13 && g.driverWork.session == 1,"a new preparation starts again from its own first session");
            g.prepAt = 0;
            play("coroq-state driver-work 40 2 300 200 0 0","series-s");
            need(g.driverWork.again == 2 && g.driverWork.console == "series-s" && g.console == "series-x","the other console's shaders are other ones");
            var more = new JournalSession(); more.Push("coroq-state driver-work 40 3 300 200 0 0");
            shell.NoteDriverWork(g,"series-s",more);
            shell.SettingsSaved.GetAwaiter().GetResult();
            read = Preferences.Load(home).library.Single();
            need(read.driverWork.again == 3 && read.console == "series-x","kept with the console the player chose: " + read.console);
            g.driverWork.console = "series-9"; g.Validate();
            need(g.driverWork == null,"a record no launcher writes is left out");
        } finally { Motion.Still = still; }
    }
}
}
