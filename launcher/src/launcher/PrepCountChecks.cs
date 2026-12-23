// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Windows.Threading;

namespace Coroq {
internal sealed partial class Shell {
    internal static void PrepCountChecks(string root,string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("prepCount: " + what); };
        Func<string,string> text = name => {
            using (var r = new StreamReader(Assembly.GetExecutingAssembly().GetManifestResourceStream(name))) return r.ReadToEnd();
        };
        string count = text("case-prep-count.txt"), made = text("case-prep-run.txt");
        const string after = "precompile-check 0\nprecompile scope essential 0 9509\nprecompile-waiting 54\nprecompile-manifest 104400 104345 55\n";
        UiContext();
        string title = Path.Combine(root,"fixture");
        Directory.CreateDirectory(title);
        File.WriteAllText(Path.Combine(title,"MicrosoftGame.config"),
            "<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        string path = Path.Combine(title,"title.exe"), log = Path.Combine(home,"launcher.log");
        File.WriteAllText(path,"stand-in");
        string before = Environment.GetEnvironmentVariable(Precompile.WaitingApart);
        bool quiet = NoWindowsNotice;
        BackgroundProbe = delegate {};
        EngineRunningProbe = () => false;
        EnginePidsProbe = () => new int[0];
        Precompile.ReadProbe = (console,progress) => 0;
        try {
            NoWindowsNotice = true;
            Environment.SetEnvironmentVariable(Precompile.WaitingApart,null);
            var p = new Preferences { onboarded = true, language = "en", prepLevel = "essential", data = Path.Combine(root,"data"), cache = Path.Combine(root,"cache") };
            var shell = new Shell(home,p,false);
            var g = shell.AddGame(path);
            Action played = delegate {
                g.shaders = "ready"; g.autoPrepare = g.fullWanted = g.prepPartial = false;
                g.pipelines = 9500; g.prepared = 9441; g.waiting = g.prepMissing = 59; g.prepFailed = 0;
                g.prepAt = 100; g.worldAt = 90; g.prepCheckedWorldAt = 0;
                g.fullChecked = true; g.fullLeft = 0;
            };
            var asked = new List<int>();
            bool done = false;
            Precompile.CountProbe = (console,scope) => done ? after : count;
            Precompile.RunProbe = (console,total) => {
                asked.Add(total);
                var report = new PrecompileReport();
                WarmupProgress last = null;
                foreach (var line in made.Split('\n')) {
                    report.Add(line);
                    var value = Precompile.Parse(line);
                    if (value != null) last = value;
                    int? waiting = Precompile.WaitingOnly(line);
                    if (waiting.HasValue) last.Waiting = waiting.Value;
                }
                report.Into(last);
                done = true;
                return Precompile.Outcome(0,null,last);
            };
            Action session = delegate {
                shell.autoWarm = g;
                shell.RunWarmup(g);
                DateTime until = DateTime.UtcNow.AddSeconds(30);
                while (shell.warmGame != null) {
                    if (DateTime.UtcNow >= until) throw new TimeoutException("prepCount: the preparation after the session did not end");
                    var frame = new DispatcherFrame();
                    Dispatcher.CurrentDispatcher.BeginInvoke(DispatcherPriority.Background,new Action(delegate { frame.Continue = false; }));
                    Dispatcher.PushFrame(frame);
                    Thread.Sleep(5);
                }
            };
            Func<string> state = () => g.prepared + " made of " + g.pipelines + ", " + g.prepMissing + " waiting, " + g.waiting + " set apart, " + g.shaders;

            played();
            need(Precompile.ParseCheck(count) == 10,"the launch asks for the shaders the engine counts");
            session();
            need(asked.SequenceEqual(new[]{10}),"the preparation after the session makes the same ones: " + String.Join(", ",asked));
            need(state() == "9455 made of 9509, 54 waiting, 54 set apart, ready","the engine's numbers after it: " + state());
            need(g.prepLast != null && g.prepLast.made == 10 && g.prepLast.asked == 10,"what it made");
            var said = File.ReadAllLines(log);
            need(said.Any(l => l.Contains("counted (Essential): 10 to make, 54 waiting for the game to give them, 9509 in all"))
                && said.Any(l => l.Contains("after the session (Essential, the level chosen Essential): ended, 10 of 10 made in this run; the game ready (9455 of 9509)")),
                "the log: " + String.Join(" | ",said.Where(l => l.Contains("counted") || l.Contains("after the session"))));

            asked.Clear();
            g.worldAt = g.prepAt + 1;
            session();
            need(asked.Count == 0 && state() == "9455 made of 9509, 54 waiting, 54 set apart, ready" && !g.WorldSincePrep,"nothing new: nothing made, " + state());
            g.pipelines = 9563; g.prepared = 9504;
            session();
            need(asked.Count == 0 && g.prepared == 9455 && g.pipelines == 9509,"a count that was wrong is put right: " + state());

            g.prepFailed = 2; g.waiting = 56; g.prepPartial = true;
            need(Precompile.AlreadyPrepared(g,2) && !Precompile.AlreadyPrepared(g,3),"those that fail each time are not tried after every game");
            Precompile.RecordAlreadyPrepared(g,new ScopeCount { Total = 9509, Left = 2, Waiting = 54 },2);
            need(g.prepFailed == 2 && g.prepared == 9453 && g.waiting == 56 && g.PartlyPrepared,"the failures stay told: " + state());
            Precompile.RecordAlreadyPrepared(g,new ScopeCount { Total = 9509, Left = 0, Waiting = 54 },0);
            need(g.prepFailed == 0 && g.prepared == 9455 && g.waiting == 54 && !g.PartlyPrepared,"until the game makes them: " + state());

            played();
            Environment.SetEnvironmentVariable(Precompile.WaitingApart,"0");
            need(Precompile.AlreadyPrepared(g,10),"the former comparison, by its switch");
            Console.WriteLine("prepCount: the engine's count read the same by the launch and by the preparation after a session");
        } finally {
            Environment.SetEnvironmentVariable(Precompile.WaitingApart,before);
            BackgroundProbe = null; EngineRunningProbe = null; EnginePidsProbe = null;
            Precompile.ReadProbe = null; Precompile.CountProbe = null; Precompile.RunProbe = null;
            NoWindowsNotice = quiet;
        }
    }
}
}
