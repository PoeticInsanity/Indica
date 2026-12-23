// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;
using System.Windows;

namespace Coroq {
internal sealed partial class Shell {
    internal static void PrepRoomChecks(string root,string home) {
        const string feature = "COROQ_PREP_ROOM";
        UiContext(); Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("prepRoom: " + what); };
        string title = Directory.CreateDirectory(Path.Combine(root,"fixture")).FullName, path = Path.Combine(title,"title.exe"), previous = Environment.GetEnvironmentVariable(feature);
        File.WriteAllText(Path.Combine(title,"MicrosoftGame.config"),"<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(path,"stand-in");
        bool quiet = NoWindowsNotice;
        long cacheFree = 40L << 30, driverFree = 40L << 30;
        int counted = 0, ran = 0;
        try {
            NoWindowsNotice = true;
            Environment.SetEnvironmentVariable(feature,null);
            EngineRunningProbe = () => false; EnginePidsProbe = () => new int[0]; BackgroundProbe = g => {};
            Precompile.ReadProbe = (console,progress) => 0; Precompile.ScopeProbe = console => 1000;
            Precompile.CheckProbe = (console,scope) => { counted++; return 1000; };
            var p = new Preferences { onboarded = true, language = "en", prepLevel = "essential", data = Path.Combine(root,"data"), cache = Path.Combine(root,"cache") };
            FreeProbe = where => Files.Names.Equals(where,p.ActiveCache) ? cacheFree : driverFree;
            string drive = Path.GetPathRoot(Path.GetFullPath(p.ActiveCache)).TrimEnd('\\'), driverDrive = Path.GetPathRoot(DriverCache.Folder).TrimEnd('\\');
            Func<bool,Shell> prepared = fills => {
                counted = ran = 0;
                var made = new Shell(home,p,false) { view = new Size(1280,800) };
                p.library.Clear();
                var entry = made.AddGame(path); entry.shaders = "needed"; entry.prepared = 0;
                Precompile.RunProbe = (console,total) => {
                    ran++;
                    if (fills) cacheFree = 700L << 20;
                    made.Dispatcher.Invoke(new Action(made.PrepGuardTick));
                    var last = Precompile.Parse("precompile " + (made.warmSkip ? 300 : total) + " " + total + " 0");
                    last.Skipped = made.warmSkip;
                    return Precompile.Outcome(0,null,last);
                };
                made.Go("details",entry); made.Lay();
                made.RunWarmup(entry);
                Pump(() => made.warmGame == null,20000); made.Lay();
                need(made.warmGame == null,"the preparation did not end");
                return made;
            };
            Func<Shell,string,long,bool> told = (made,where,free) => {
                string sentence = made.T("prepNoRoom",where,made.Size(free)), kept;
                return made.prepFailures.TryGetValue(made.current,out kept) && kept == sentence && LogicalTexts(made.toastHost).Any(t => t.Contains(sentence));
            };

            var shell = prepared(false);
            need(ran == 1 && shell.current.prepared == 1000 && shell.current.shaders == "ready" && !shell.prepFailures.ContainsKey(shell.current),"room enough: prepared as ever, " + shell.current.prepared);

            shell = prepared(true);
            need(ran == 1 && shell.current.prepared == 300 && told(shell,drive,700L << 20),"a drive that fills up: stopped, what is made kept and the drive named: " + ran + ", " + shell.current.prepared + ", "
                + String.Join(" | ",shell.prepFailures.Values) + " | " + String.Join(" | ",LogicalTexts(shell.toastHost)));
            var facts = shell.ShaderFactsOf(shell.current); facts.Available = true;
            var state = ShaderState.Of(facts);
            need(state.Phase == ShaderPhase.Stopped && state.Offers(ShaderAct.PlayNow) && state.Offers(ShaderAct.Resume),"the player may play at once, or resume: " + state.Phase + ", " + state.Can);

            shell = prepared(false);
            need(counted == 0 && ran == 0 && told(shell,drive,700L << 20),"a drive already full: nothing is started: " + counted + ", " + ran);
            cacheFree = 40L << 30; driverFree = 100L << 20;
            shell = prepared(false);
            need(counted == 0 && ran == 0 && told(shell,driverDrive,100L << 20),"the drive of the graphics driver's cache counts too");

            Environment.SetEnvironmentVariable(feature,"0");
            shell = prepared(false);
            need(ran == 1 && shell.current.prepared == 1000 && shell.prepFailures.Count == 0,"switched off: it goes on");
        } finally {
            Environment.SetEnvironmentVariable(feature,previous);
            FreeProbe = null; EngineRunningProbe = null; EnginePidsProbe = null; BackgroundProbe = null; NoWindowsNotice = quiet;
            Precompile.ReadProbe = null; Precompile.ScopeProbe = null; Precompile.CheckProbe = null; Precompile.RunProbe = null;
        }
        Console.WriteLine("prepRoom: a preparation stops before a drive is full, keeps what is made and names the drive");
    }
}
}
