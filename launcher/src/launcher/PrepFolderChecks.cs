// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;
using System.Windows;

namespace Coroq {
internal sealed partial class Shell {
    internal static void PrepFolderChecks(string root,string home) {
        const string feature = "COROQ_PREP_FOLDER";
        UiContext(); Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("prepFolder: " + what); };
        string title = Directory.CreateDirectory(Path.Combine(root,"fixture")).FullName, path = Path.Combine(title,"title.exe"), previous = Environment.GetEnvironmentVariable(feature);
        File.WriteAllText(Path.Combine(title,"MicrosoftGame.config"),"<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(path,"stand-in");
        string cache = Directory.CreateDirectory(Path.Combine(root,"closed")).FullName, denied = new System.ComponentModel.Win32Exception(5).Message.Trim().TrimEnd('.');
        bool quiet = NoWindowsNotice;
        int counted = 0, ran = 0;
        try {
            NoWindowsNotice = true;
            Environment.SetEnvironmentVariable(feature,null);
            EngineRunningProbe = () => false; EnginePidsProbe = () => new int[0]; BackgroundProbe = g => {};
            FreeProbe = where => 40L << 30;
            Precompile.ReadProbe = (console,progress) => 0; Precompile.ScopeProbe = console => 1000;
            Precompile.CheckProbe = (console,scope) => { counted++; return 1000; };
            Precompile.RunProbe = (console,total) => { ran++; return Precompile.Outcome(0,null,Precompile.Parse("precompile " + total + " " + total + " 0")); };
            Func<string,Shell> prepared = code => {
                counted = ran = 0;
                var p = new Preferences { onboarded = true, language = code, prepLevel = "essential", data = Path.Combine(root,"data"), cache = cache };
                var made = new Shell(home,p,false) { view = new Size(1280,800) };
                var entry = made.AddGame(path); entry.shaders = "needed"; entry.prepared = 0;
                made.Go("details",entry); made.Lay();
                made.RunWarmup(entry);
                Pump(() => made.warmGame == null,20000); made.Lay();
                need(made.warmGame == null,"the preparation did not end");
                return made;
            };
            var open = prepared("en");
            need(ran == 1 && open.current.shaders == "ready" && open.prepFailures.Count == 0,"a folder that takes files: prepared as ever");
            Refusing(cache,true);
            try {
                foreach (string code in Locale.Codes) {
                    var shell = prepared(code);
                    string sentence = shell.T("cacheUnwritable",cache,denied), kept;
                    need(counted == 0 && ran == 0,code + ": nothing is started in a folder Windows protects: " + counted + ", " + ran);
                    need(shell.prepFailures.TryGetValue(shell.current,out kept) && kept == sentence && LogicalTexts(shell.toastHost).Any(t => t.Contains(sentence)),
                        code + ": the folder is named: " + String.Join(" | ",shell.prepFailures.Values));
                }
                Environment.SetEnvironmentVariable(feature,"0");
                prepared("en");
                need(ran == 1,"switched off: the engine is started, as before");
            } finally { Refusing(cache,false); }
        } finally {
            Environment.SetEnvironmentVariable(feature,previous);
            FreeProbe = null; EngineRunningProbe = null; EnginePidsProbe = null; BackgroundProbe = null; NoWindowsNotice = quiet;
            Precompile.ReadProbe = null; Precompile.ScopeProbe = null; Precompile.CheckProbe = null; Precompile.RunProbe = null;
        }
        Console.WriteLine("prepFolder: a preparation whose folder cannot be written names it before it starts, in every language");
    }
}
}
