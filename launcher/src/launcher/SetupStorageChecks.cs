// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;
using System.Windows.Automation;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static void SetupStorageChecks(string root,string home,Preferences initial) {
        const string feature = "COROQ_SETUP_STORAGE";
        Action<bool,string> need = (ok,why) => {
            if (!ok) throw new InvalidOperationException("setupStorage: " + why);
        };
        string saved = Environment.GetEnvironmentVariable(feature);
        try {
            Environment.SetEnvironmentVariable(feature,null);
            UiContext();
            var shell = new Shell(home,new Preferences { language = "en" },true);
            shell.prefs.library.Clear();
            shell.page = "setup";
            shell.setupStep = SetupIndex("shaders");
            shell.RenderPage(false);
            var names = LogicalAll<Button>(shell.stage).Select(b => AutomationProperties.GetName(b)).ToList();
            foreach (string key in new[]{"gameTabSaves","stepShaders"})
                need(names.Contains(shell.T(key) + ", " + shell.T("move")),"last step " + key + " (" + String.Join(" | ",names) + ")");
            Environment.SetEnvironmentVariable(feature,"0");
            shell.RenderPage(false);
            need(!LogicalAll<Button>(shell.stage).Any(b => NameOf(b) == shell.T("gameTabSaves") + ", " + shell.T("move")),"switch");
            Environment.SetEnvironmentVariable(feature,null);

            Func<Action,string> refused = act => {
                try { act(); } catch (Problem e) { return e.Message; }
                return null;
            };
            need(refused(() => StorageChoice.Select(initial,home,Product.Base,false)) == "storageProgram","program folder");
            need(refused(() => StorageChoice.Select(initial,home,home,true)) == "overlap","settings");
            need(refused(() => StorageChoice.Select(initial,home,initial.data,true)) == "overlap","data");
            string parent = Path.Combine(root,"other"), game = Directory.CreateDirectory(Path.Combine(root,"sample")).FullName;
            string image = Path.Combine(game,"sample.exe");
            File.WriteAllBytes(image,new byte[0]);
            File.WriteAllText(Path.Combine(game,"MicrosoftGame.Config"),"<Game><ExecutableList><Executable Name='sample.exe'/></ExecutableList></Game>");
            initial.library.Add(new GameEntry { path = image });
            need(refused(() => StorageChoice.Select(initial,home,game,true)) == "storageGame","installation");
            var away = new GameEntry { path = Path.Combine(root,"unplugged","gone.exe") };
            initial.library.Insert(0,away);
            need(refused(() => StorageChoice.Select(initial,home,game,true)) == "storageGame","installation, with another game that is not there");
            need(refused(() => StorageChoice.Select(initial,home,Directory.CreateDirectory(parent).FullName,true)) == null,"a game that is not there refuses every folder");
            File.WriteAllText(Path.Combine(game,"MicrosoftGame.Config"),"unreadable");
            need(refused(() => StorageChoice.Select(initial,home,game,true)) == "storageGame","the folder of a game that cannot be read");
            initial.library.Clear();
            Func<string> free = () => FolderIssue.Describe(new Problem("overlap"),"cache",home,initial,home).Folder.Suggestion;
            string offered = free();
            initial.library.Add(away);
            need(free() == offered,"a game that is not there takes the suggested folder away");
            initial.library.Clear();

            Directory.CreateDirectory(initial.data);
            File.WriteAllText(Path.Combine(initial.data,"save"),"original");
            var p = initial;
            foreach (bool cache in new[]{false,true}) {
                var next = StorageChoice.Select(p,home,parent,cache);
                string dest = cache ? next.cache : next.data;
                Relocation.Move(cache ? p.cache : p.data,dest,n => {},useNew => (useNew ? next : p).Write(home));
                p = Preferences.Load(home);
                need(Directory.Exists(dest) && (cache ? p.ActiveCache : p.ActiveData) == dest,"saved selection");
            }
            need(p.ActiveData == Path.Combine(parent,"Indica-data") && p.ActiveCache == Path.Combine(parent,"Indica-cache") &&
                File.ReadAllText(Path.Combine(p.ActiveData,"save")) == "original","separate subfolders");
            need(refused(() => StorageChoice.Select(initial,home,parent,true)) == "destinationExists","no overwrite");
            foreach (string code in Locale.Codes) {
                var l = new Locale(code);
                foreach (string key in new[]{"setupFolders","storageProgram","storageGame","storageBusy"})
                    need(!String.IsNullOrWhiteSpace(l.T(key)),key);
            }
        } finally { Environment.SetEnvironmentVariable(feature,saved); }
        Console.WriteLine("setupStorage: both folders on the last step, refusal, relocation, reload");
    }
}
}
