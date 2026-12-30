// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class CliMods {
    static readonly string[] Reads = {"list","check","status"};
    static readonly string[] Archives = {".zip",".7z",".rar",".tar",".gz"};
    static readonly Dictionary<string,string> CoreFiles = new Dictionary<string,string> { {"ViceHook","ViceHook.dll"}, {"ScriptHook","shvi_core.dll"} };
    internal const string Plugins = "plugins", RemovedName = "removed";
    internal static bool Reading(Cli.Request r) { return Reads.Contains(r.Sub) || r.DryRun; }
    static Locale Words { get { return CliExtras.English; } }
    static string Home { get { return CliExtras.ModFolders()[0]; } }
    static bool Unread(Exception e) { return e is IOException || e is UnauthorizedAccessException; }

    internal static int Read(Cli.Request r,string home,Preferences prefs) {
        switch (r.Sub) {
            case "check": return Check(r,home,prefs);
            case "status": return Status(home,prefs);
            case "add": return Preview(r,home,prefs);
            default: return List(prefs);
        }
    }

    sealed class Row {
        internal string Name, Path, Listed, Loader;
        internal DllKind Kind;
        internal bool Hook, On, Legacy, Elsewhere;
        internal int Order;
        internal bool Found { get { return Path != null; } }
        internal string Word { get { return Hook ? "hook" : Mods.Script(Name) ? "asi" : "dll"; } }
    }
    static DllKind KindOf(string path,out string loader) {
        loader = null;
        try { return Mods.KindOf(path,out loader); } catch (Exception e) { if (!Unread(e)) throw; return DllKind.Mod; }
    }
    static List<Row> Rows(Preferences prefs) {
        var on = prefs.scriptHooks ?? new List<string>(); var off = prefs.scriptHooksOff ?? new List<string>();
        var files = Mods.Scan(CliExtras.ModFolders()).Where(f => !on.Concat(off).Contains(f.Path,Files.Names)).ToList();
        var rows = Mods.Rows(CliExtras.ModNames(prefs),files).Select(r => {
            var row = new Row { Name = r.Name, Path = r.File == null ? null : r.File.Path, On = r.Order > 0, Order = r.Order, Legacy = r.File != null && r.File.Legacy };
            row.Kind = row.Path == null ? DllKind.Mod : KindOf(row.Path,out row.Loader);
            row.Hook = row.Kind == DllKind.Hook;
            return row;
        }).ToList();
        Func<List<string>,bool,IEnumerable<Row>> hooks = (paths,are) => paths.Select((p,i) => new Row { Name = Path.GetFileName(p), Listed = p, Path = File.Exists(p) ? p : null, Hook = true, Kind = DllKind.Hook, On = are, Order = are ? i + 1 : 0 });
        return rows.Where(r => r.On && !Mods.Script(r.Name)).Concat(hooks(on,true)).Concat(rows.Where(r => r.On && Mods.Script(r.Name))).Concat(rows.Where(r => !r.On)).Concat(hooks(off,false)).ToList();
    }
    static List<string> Own(Preferences prefs) { return prefs.library.Where(x => x != null && x.ownMods).Select(x => x.Title).ToList(); }
    static string OwnWords(List<string> own) { return own.Count > 0 ? " Games with their own list: " + String.Join(", ",own) + "." : ""; }
    static string FolderOf(string path) { return path == null ? null : Product.Shown(Path.GetDirectoryName(path)); }

    static int List(Preferences prefs) {
        var rows = Rows(prefs);
        foreach (var row in rows)
            Cli.Say("mod",new Dictionary<string,object> { {"name",row.Name}, {"enabled",row.On}, {"order",row.On ? (object)row.Order : null}, {"kind",row.Word}, {"found",row.Found}, {"legacy",row.Legacy},
                {"folder",FolderOf(row.Path)} },(row.On ? "[on]  " : "[off] ") + row.Name + (row.Hook ? "  (script hook)" : "") + (row.Found ? "" : "  (file missing)"));
        var own = Own(prefs);
        Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","mods"}, {"mods",rows.Count}, {"enabled",rows.Count(x => x.On)}, {"own_lists",own}, {"folder",Product.Shown(Home)} },
            rows.Count + " mod(s), " + rows.Count(x => x.On) + " on." + OwnWords(own));
        return Cli.Ok;
    }

    internal static readonly string[] StateKeys = {"event","name","kind","enabled","state","why","needs","said"};
    static int Status(string home,Preferences prefs) {
        var loads = ModLoads.Read(home);
        bool runs = CliExtras.Engines().Count > 0;
        var rows = Rows(prefs);
        var seen = new HashSet<string>(rows.Select(r => r.Name),Files.Names);
        var elsewhere = loads.Notes.Where(n => !seen.Contains(n.Key)).Select(n => new Row { Name = n.Key, Path = n.Value.Path, Hook = n.Value.Hook, Elsewhere = true }).ToList();
        var count = new Dictionary<string,int>();
        foreach (var row in rows.Concat(elsewhere)) {
            LoadNote note;
            loads.Notes.TryGetValue(row.Name,out note);
            string state = note == null ? (!row.On ? "off" : loads.Cut ? "unknown" : "not_in_last_start") : note.Conflict ? "conflict" : note.Left ? "left_to_loader" : note.Loaded ? "loaded" : "failed";
            string why = note == null || note.Loaded && !note.Conflict ? null : note.Conflict ? Words.T("modsStateConflict") : ModLoads.Why(Words,Mods.Script(row.Name),note.Reason) ?? Words.T("modsRefused");
            string said = note == null || note.Reason == null ? null : AgentStore.Bounded(CliExtras.MaskedLines(home,new[]{ note.Reason },1)[0]);
            int n; count.TryGetValue(state,out n); count[state] = n + 1;
            Cli.Say("mod_state",new Dictionary<string,object> { {"name",row.Name}, {"kind",row.Word}, {"enabled",row.Elsewhere ? null : (object)row.On}, {"state",state}, {"why",why},
                {"needs",note == null ? new List<string>() : ModLoads.MissingFiles(note.Reason).ToList()}, {"said",said} },
                "[" + state.Replace('_',' ') + "] " + row.Name + (why != null ? ": " + why : ""));
        }
        Func<string,int> of = state => { int n; return count.TryGetValue(state,out n) ? n : 0; };
        Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","mods"}, {"mode","status"}, {"running",runs}, {"last_start",loads.Began.HasValue && !loads.Cut ? loads.Began.Value.ToString("yyyy-MM-dd'T'HH:mm:ss'Z'",CultureInfo.InvariantCulture) : null},
            {"loaded",of("loaded") + of("left_to_loader")}, {"failed",of("failed")}, {"conflicts",of("conflict")}, {"own_lists",Own(prefs)}, {"session_log",prefs.sessionLog} },
            (prefs.sessionLog ? "" : "The session log is off (Settings, Privacy): " + (loads.Found ? "what follows comes from an earlier start. " : "")) + (!loads.Found ? prefs.sessionLog ? "No game has started yet: nothing to say of the mods." : "nothing is known of the mods." : loads.Cut ? "The log of that long session no longer holds its start: what became of its mods is not known." : (runs && prefs.sessionLog ? "The game that runs: " : "The last start: ") + (of("loaded") + of("left_to_loader")) + " loaded, " + of("failed") + " refused, " + of("conflict") + " in conflict."));
        return Cli.Ok;
    }

    static string Reason(string home,Exception e) { return CliExtras.MaskedLines(home,new[]{ Files.Reason(e) },1)[0]; }
    static int Missing(string path) { return Cli.Fail(Cli.NoGame,"not_found","nothing at " + Product.Shown(path),"missing.mod"); }
    static int Say(string why) { return Cli.Fail(Cli.Refused,null,why); }
    internal static Func<string,DriveType> DriveProbe;
    static string Place(string said,out int code) {
        code = Cli.Ok;
        bool plain;
        string path = ModFacts.Named(said,out plain);
        if (path == null) { code = Cli.Fail(Cli.Usage,"bad_id","a file or a folder of this PC, by its full path (C:\\folder\\mod.dll): no network path, no wildcard, no invisible character"); return null; }
        string root = path.Substring(0,3);
        DriveType drive;
        try { drive = DriveProbe != null ? DriveProbe(root) : new DriveInfo(root).DriveType; } catch (ArgumentException) { drive = DriveType.Unknown; }
        if (drive == DriveType.Network) { code = Cli.Fail(Cli.Refused,"outside_root","a network drive: copy the mod to this PC first"); return null; }
        bool folder = Directory.Exists(path);
        if (!folder && Archives.Contains(Path.GetExtension(path),Files.Names)) { code = Say(Path.GetFileName(path) + " is an archive, which Indica does not open: extract it into a folder of its own, then give that folder"); return null; }
        if (!folder && !Mods.Library(path) && !Mods.Script(path)) { code = Say(Path.GetFileName(path) + ": " + Words.T("modsNotDll")); return null; }
        if (!folder && !File.Exists(path)) { code = Missing(path); return null; }
        try { Files.NoLinks(path); } catch (Problem) { code = Cli.Fail(Cli.Refused,"outside_root","a link on the way to " + Product.Shown(path) + ": give the real folder"); return null; }
        return path;
    }

    internal static string OwnFolder;
    static bool OwnName(string path) {
        string home = OwnFolder ?? Product.Base, name = Path.GetFileName(path);
        Func<string,SearchOption,bool> has = (folder,how) => Directory.Exists(folder) && Directory.GetFiles(folder,name,how).Length > 0;
        return Mods.Library(path) && (has(home,SearchOption.TopDirectoryOnly) || has(Path.Combine(home,"native"),SearchOption.AllDirectories));
    }
    static string Taken(string path) { return Path.GetFileName(path) + " has the name of one of Indica's own libraries: Indica takes no mod under that name"; }
    static List<string> Games(Preferences prefs) { return StorageChoice.GameFolders(prefs).ToList(); }
    static string Barred(string path,bool folder,List<string> games) {
        if (!folder && OwnName(path)) return Taken(path);
        return games.Any(root => Files.Within(path,root) || folder && Files.Within(root,path)) ? "it is in a game's folder, from which Indica takes no mod: move the mod's own files to a folder of their own first" : null;
    }

    sealed class Loader { internal string Folder; internal bool On; }
    static bool CoreOf(string loader,string hook) {
        string name = Path.GetFileName(hook), core;
        return CoreFiles.TryGetValue(loader,out core) ? Files.Names.Equals(name,core) : name.StartsWith(loader,StringComparison.OrdinalIgnoreCase);
    }
    static Loader LoaderFor(Preferences prefs,string loader) {
        foreach (bool on in new[]{ true,false }) {
            string hook = ((on ? prefs.scriptHooks : prefs.scriptHooksOff) ?? new List<string>()).FirstOrDefault(p => CoreOf(loader,p) && File.Exists(p));
            if (hook != null) return new Loader { On = on, Folder = loader == "ViceHook" ? Path.GetDirectoryName(hook) : Path.Combine(Path.GetDirectoryName(hook),Plugins) };
        }
        return null;
    }
    static List<string> Libraries(Preferences prefs) {
        var folders = new List<string> { Home };
        folders.AddRange((prefs.scriptHooks ?? new List<string>()).Select(Path.GetDirectoryName));
        return folders;
    }
    static bool TakesWindowsName(string path) { return Mods.Library(path) && File.Exists(Path.Combine(Environment.SystemDirectory,Path.GetFileName(path))); }

    internal static readonly string[] FileKeys = {"event","file","kind","loads","entry","loader","loader_installed","place","folder","needs","windows_name","draws","version","bytes","in_mods_folder","enabled","say"};
    static Dictionary<string,object> FileJson(Preferences prefs,string root,ModFacts f,List<Row> rows,List<string> games) {
        var loader = f.Loader == null ? null : LoaderFor(prefs,f.Loader);
        bool takes = f.Kind == DllKind.Mod && f.Loader == null && TakesWindowsName(f.Path);
        string barred = f.Loads || f.Kind == DllKind.Plugin ? Barred(f.Path,false,games) : null;
        string place = barred != null || !f.Loads && f.Kind != DllKind.Plugin ? "none" : f.Kind == DllKind.Hook ? "own_folder" : f.Loader != null ? "loader" : "mods";
        string folder = place == "own_folder" ? Path.GetDirectoryName(f.Path) : place == "mods" ? Home : loader != null ? loader.Folder : null;
        var needs = f.Loads || f.Kind == DllKind.Plugin ? f.Missing(Libraries(prefs)) : new List<string>();
        var here = rows.FirstOrDefault(r => Files.Names.Equals(r.Name,Path.GetFileName(f.Path)));
        string file = Files.Names.Equals(root,f.Path) ? Path.GetFileName(f.Path) : f.Path.Substring(root.Length).TrimStart('\\');
        string say = f.Kind == DllKind.Wrong ? "Not a library: a damaged file, or another kind of file." : f.Kind == DllKind.Narrow ? "Not a 64-bit library: the game cannot load it."
            : barred != null ? "Not taken: " + barred + "."
            : f.Kind == DllKind.Hook ? "A script hook: keep all the files it came with beside it, and add this one. Indica uses it where it is."
                + (f.Entry == ModFacts.OwnEntry ? "" : " Its entry point was named for another launcher: if Indica does not take it, mods status says so after the next session.")
            : f.Loader != null ? "Made for " + f.Loader + (f.Kind == DllKind.Plugin ? ", which has to start it" : "") + ": it goes " + (f.Loader == "ViceHook" ? "beside ViceHook.dll" : "into the plugins folder of " + f.Loader)
                + (loader == null ? ". " + f.Loader + " is not among Indica's script hooks yet." : loader.On ? "." : ". " + f.Loader + " is turned off in Indica.")
            : takes ? "It has the name of a Windows library: it was made to sit beside a game, where Indica loads no mod. Look first on its author's page for a version made as a script hook."
            : "A mod: Indica copies it into its mods folder. The other files it came with (an .ini, for example) go there too, by hand.";
        if (needs.Count > 0) say += " Not found on this PC: " + String.Join(", ",needs) + ".";
        if (f.Draws.Count > 0) say += " It may draw over the game: with generated frames or another overlay, its menu can flicker or stay hidden.";
        return new Dictionary<string,object> { {"file",file}, {"kind",f.Word}, {"loads",f.Loads}, {"entry",f.Entry}, {"loader",f.Loader}, {"loader_installed",f.Loader == null ? null : (object)(loader != null)},
            {"place",place}, {"folder",folder == null ? null : Product.Shown(folder)}, {"needs",needs}, {"windows_name",takes}, {"draws",f.Draws.ToList()}, {"version",AgentStore.Bounded(f.Version)}, {"bytes",f.Bytes},
            {"in_mods_folder",here != null && here.Path != null && Files.Within(here.Path,Home)}, {"enabled",here != null && here.On}, {"say",say} };
    }
    static int Check(Cli.Request r,string home,Preferences prefs) {
        int code;
        string path = Place(r.Words[0],out code);
        if (path == null) return code;
        bool folder = Directory.Exists(path);
        ModFacts.Folder under = null;
        var kinds = new List<string>();
        try {
            if (folder) under = ModFacts.Under(path);
            var rows = Rows(prefs);
            var games = Games(prefs);
            foreach (string file in folder ? under.Libraries : new List<string>{ path }) {
                var d = FileJson(prefs,path,ModFacts.Read(file),rows,games);
                kinds.Add((string)d["kind"]);
                Cli.Say("mod_file",d,d["file"] + "  [" + ((string)d["kind"]).Replace('_',' ') + "]  " + d["say"]);
            }
        } catch (Exception e) { if (!Unread(e)) throw; return Cli.Fail(Cli.Failed,null,"cannot read " + Product.Shown(path) + ": " + Reason(home,e)); }
        int hooks = kinds.Count(k => k == "hook");
        string next = kinds.Count == 0 ? "No .dll and no .asi here: not a mod Indica can load." : folder && hooks == 1 ? "One script hook: mods add on this folder copies it whole into the mods folder and turns it on."
            : hooks > 1 ? "Several script hooks: use one loader only. mods add on that file uses it where it is." : folder ? "No script hook: mods add takes these files one by one." : "mods add --dry-run says what Indica would do with it.";
        Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","mods"}, {"mode","check"}, {"path",Product.Shown(path)}, {"is_folder",folder}, {"files",kinds.Count}, {"script_hooks",hooks},
            {"other_files",folder ? under.Files.Count - under.Libraries.Count : 0}, {"programs",folder && kinds.Count > 0 ? under.Programs.Take(20).ToList() : new List<string>()}, {"cut",folder && under.Cut}, {"next",next} },next);
        return Cli.Ok;
    }

    sealed class Adding {
        internal string Action, Name, From, To, Hook, Loader;
        internal bool LoaderOn, Replaces;
        internal ModFacts Facts;
        internal int Count = 1;
        internal long Bytes;
        internal List<string> Needs = new List<string>(), Programs = new List<string>();
        internal readonly List<KeyValuePair<string,string>> Copies = new List<KeyValuePair<string,string>>();
        internal readonly List<string> Folders = new List<string>();
        internal bool Nothing { get { return Action == "none"; } }
    }
    static string Differs(string name) {
        return "another " + name + " is already there: --replace puts this one in its place and keeps the old file with the removed mods";
    }
    static Adding AddingOf(Cli.Request r,string home,Preferences prefs,out int code) {
        string path = Place(r.Words[0],out code);
        if (path == null) return null;
        try {
            bool folder = Directory.Exists(path);
            string barred = Barred(path,folder,Games(prefs));
            if (barred != null) { code = Say(barred); return null; }
            return folder ? FolderAdding(path,prefs,out code) : FileAdding(path,r.Replace,prefs,out code);
        }
        catch (Exception e) { if (!Unread(e)) throw; code = Cli.Fail(Cli.Failed,null,"cannot read " + Product.Shown(path) + ": " + Reason(home,e)); return null; }
    }
    static void Use(Adding it,string hook,Preferences prefs) {
        it.Hook = hook;
        if ((prefs.scriptHooks ?? new List<string>()).Contains(hook,Files.Names)) it.Action = "none";
    }
    static bool Unfit(Preferences prefs,Adding it,out int code) {
        code = Cli.Ok;
        if (it.Hook != null && ModFacts.Hidden(it.Hook)) { code = Say("a name in this folder holds characters that cannot be shown: rename the file first"); return true; }
        if (it.Hook != null && !Preferences.HookPath(it.Hook)) { code = Say(it.Name + ": a script hook's path holds no semicolon"); return true; }
        if (it.Hook == null || it.Nothing || (prefs.scriptHooks ?? new List<string>()).Count < Mods.HookLimit) return false;
        code = Say(Words.T("scriptHooksFull",Mods.HookLimit));
        return true;
    }
    static Adding FileAdding(string path,bool replace,Preferences prefs,out int code) {
        code = Cli.Ok;
        string name = Path.GetFileName(path), mods = Home;
        if (!Mods.ValidName(name)) { code = Say(name + ": " + Words.T("modsNotDll")); return null; }
        var f = ModFacts.Read(path);
        if (f.Kind == DllKind.Narrow || f.Kind == DllKind.Wrong) { code = Say(name + ": " + Words.T(f.Kind == DllKind.Narrow ? "modsNarrow" : "modsBroken")); return null; }
        var it = new Adding { Name = name, From = path, Facts = f, Bytes = f.Bytes, Loader = f.Loader, Needs = f.Missing(Libraries(prefs)) };
        if (f.Kind == DllKind.Hook) {
            it.Action = "use"; Use(it,path,prefs);
            return Unfit(prefs,it,out code) ? null : it;
        }
        string folder = mods;
        if (f.Loader != null) {
            var loader = LoaderFor(prefs,f.Loader);
            if (loader == null) { code = Say(name + " is made for " + f.Loader + ", which is not among Indica's script hooks: add " + f.Loader + " first, then this file again"); return null; }
            if (!Files.Within(loader.Folder,mods)) { code = Say(f.Loader + " is kept outside Indica's mods folder, where Indica writes nothing: put " + name + " into " + Product.Shown(loader.Folder) + " by hand"); return null; }
            folder = loader.Folder; it.LoaderOn = loader.On;
        }
        it.To = Path.Combine(folder,name); it.Needs = f.Missing(Libraries(prefs),folder);
        string sha = Updater.HashFile(path);
        bool there = File.Exists(it.To), same = there && (Files.Names.Equals(it.To,path) || Updater.HashFile(it.To) == sha);
        if (there && !same && !replace) { code = Say(Differs(name)); return null; }
        if (!same) { it.Copies.Add(new KeyValuePair<string,string>(path,sha)); it.Replaces = there; }
        bool on = f.Loader != null || CliExtras.ModNames(prefs).Contains(name,Files.Names);
        it.Action = same ? (on ? "none" : "enable") : f.Loader != null ? "plugin" : "copy";
        return it;
    }
    static bool AmongPlugins(string root,string file) {
        return Path.GetDirectoryName(file).Substring(root.Length).Split('\\').Contains(Plugins,Files.Names);
    }
    static Adding FolderAdding(string path,Preferences prefs,out int code) {
        code = Cli.Ok;
        string mods = Home, name = Path.GetFileName(path.TrimEnd('\\'));
        if (Files.Within(path,Path.Combine(mods,RemovedName))) { code = Say("this folder holds the mods you removed: put them back from the Mods tab"); return null; }
        if (Files.Within(mods,path)) { code = Say("this folder holds Indica's mods folder: give the mod's own folder"); return null; }
        var under = ModFacts.Under(path);
        if (under.Cut || under.Bytes > ModFacts.MostBytes) { code = Say("too large for a mod's folder, or it holds a link: " + ModFacts.MostFiles + " files, " + (ModFacts.MostBytes >> 20) + " MB and " + ModFacts.MostDepth + " levels of folders at most"); return null; }
        string own = under.Libraries.FirstOrDefault(f => !Mods.Runtime(Path.GetFileName(f)) && OwnName(f));
        if (own != null) { code = Say(Taken(own)); return null; }
        var hooks = under.Libraries.Where(f => !AmongPlugins(path,f)).Where(f => { string loader; return Mods.KindOf(f,out loader) == DllKind.Hook; }).ToList();
        if (hooks.Count == 0) { code = Say("no script hook in this folder: add its .dll or .asi files one by one (mods check says what each is)"); return null; }
        if (hooks.Count > 1) { code = Say("several script hooks in this folder (" + String.Join(", ",hooks.Select(Path.GetFileName)) + "): add the one to use by its own path; it is then used where it is"); return null; }
        var facts = ModFacts.Read(hooks[0]);
        var it = new Adding { Name = Path.GetFileName(hooks[0]), From = path, Facts = facts, Bytes = under.Bytes, Count = under.Files.Count, Programs = under.Programs.Take(20).ToList(), Needs = facts.Missing(Libraries(prefs)) };
        if (Files.Within(path,mods)) { it.Action = "use"; it.From = hooks[0]; Use(it,hooks[0],prefs); return Unfit(prefs,it,out code) ? null : it; }
        if (!Confined.Name(name) || name.IndexOf(';') >= 0 || name.StartsWith(".",StringComparison.Ordinal) || Files.Names.Equals(name,RemovedName)) { code = Say("give this folder the loader's name first: " + name); return null; }
        it.To = Path.Combine(mods,name);
        if (Directory.Exists(it.To) || File.Exists(it.To)) { code = Say("a folder " + name + " is already in the mods folder: Indica does not replace it, since it may hold your own settings and scripts. Update it by hand, or remove it first"); return null; }
        it.Action = "copy_folder";
        it.Hook = it.To + hooks[0].Substring(path.Length);
        foreach (string file in under.Files) it.Copies.Add(new KeyValuePair<string,string>(file,Updater.HashFile(file)));
        it.Folders.AddRange(under.Folders);
        return Unfit(prefs,it,out code) ? null : it;
    }

    internal static readonly string[] AddKeys = {"event","schema","command","mode","dry_run","applied","action","name","kind","from","to","files","bytes","replaces","loader","needs","draws","programs","own_lists","blocked","set_aside"};
    static Dictionary<string,object> AddJson(Adding it,Preferences prefs,bool dry,bool applied) {
        return new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","mods"}, {"mode","add"}, {"dry_run",dry}, {"applied",applied}, {"action",it.Action}, {"name",it.Name}, {"kind",it.Facts.Word},
            {"from",Product.Shown(it.From)}, {"to",it.To == null ? null : Product.Shown(it.To)}, {"files",it.Count}, {"bytes",it.Bytes}, {"replaces",it.Replaces}, {"loader",it.Loader}, {"needs",it.Needs},
            {"draws",it.Facts.Draws.Count > 0}, {"programs",it.Programs}, {"own_lists",Own(prefs)} };
    }
    static string AddWords(Adding it) {
        switch (it.Action) {
            case "none": return it.Name + (it.Loader != null ? " is already beside " + it.Loader + "." : " is already in Indica and on.");
            case "enable": return it.Name + " is already in the mods folder: it is turned on.";
            case "use": return it.Name + " is used where it is, as a script hook, and turned on.";
            case "copy_folder": return "The folder (" + it.Count + " files) is copied to " + Product.Shown(it.To) + ", and " + it.Name + " turned on.";
            case "plugin": return it.Name + " is copied to " + Product.Shown(it.To) + ": " + it.Loader + " starts it" + (it.LoaderOn ? "." : ", once you turn " + it.Loader + " on.");
            default: return it.Name + " is copied to " + Product.Shown(it.To) + " and turned on" + (it.Replaces ? "; the file it replaces goes with the removed mods." : ".");
        }
    }
    static string Lacks(Adding it) { return it.Needs.Count > 0 ? Environment.NewLine + it.Name + ": " + Words.T("modsWhyFiles",Words.Listed(it.Needs.ToArray())) : ""; }
    static string Blocked(string home) { return CliExtras.WindowOpen(home) ? "window_busy" : CliExtras.Engines().Count > 0 ? "engine_running" : null; }
    static int Preview(Cli.Request r,string home,Preferences prefs) {
        int code;
        var it = AddingOf(r,home,prefs,out code);
        if (it == null) return code;
        var d = AddJson(it,prefs,true,false);
        d["blocked"] = it.Nothing ? null : Blocked(home);
        Cli.Say("result",d,AddWords(it) + (it.Nothing ? "" : Environment.NewLine + "Nothing done yet (--dry-run)." + (d["blocked"] as string == "window_busy" ? " Close the launcher's window first." : d["blocked"] != null ? " Close the game first." : ""))
            + Lacks(it));
        return Cli.Ok;
    }

    static string Lists(Preferences prefs) {
        Func<List<string>,string> list = l => String.Join(";",l ?? new List<string>());
        return list(prefs.mods) + "\n" + list(prefs.scriptHooks) + "\n" + list(prefs.scriptHooksOff);
    }
    internal static CliChanges.Plan PlanOf(Cli.Request r,string home,Preferences prefs,out int code) {
        return r.Sub == "add" ? AddPlan(r,home,prefs,out code) : TogglePlan(r,home,prefs,out code);
    }
    static bool Held(string home,out int code) {
        code = Cli.Ok;
        string why = Blocked(home);
        if (why == null) return false;
        code = why == "window_busy" ? CliChanges.WindowBusy() : CliChanges.Busy();
        return true;
    }
    static CliChanges.Plan AddPlan(Cli.Request r,string home,Preferences prefs,out int code) {
        var it = AddingOf(r,home,prefs,out code);
        if (it == null) return null;
        if (it.Nothing) return new CliChanges.Plan { Nothing = true, Data = it };
        if (Held(home,out code)) return null;
        string from = Product.Shown(Path.GetDirectoryName(it.From));
        var plan = new CliChanges.Plan { Kind = "mod-add", Data = it, Needs = it.Needs,
            Seal = CliChanges.Hash("add\n" + it.Action + "\n" + it.From + "\n" + it.To + "\n" + it.Hook + "\n" + it.Replaces + "\n" + String.Join("\n",it.Copies.Select(c => c.Key + " " + c.Value)) + "\n"
                + (it.Hook != null && it.To == null ? Updater.HashFile(it.Hook) : "") + "\n" + Lists(prefs)) };
        switch (it.Action) {
            case "use": plan.Detail = "agentConsentModUse"; plan.Args = new object[]{ it.Name,from }; break;
            case "enable": plan.Detail = "agentConsentMod"; plan.Args = new object[]{ it.Name }; break;
            case "copy_folder": plan.Detail = "agentConsentModFolder"; plan.Args = new object[]{ Product.Shown(it.From),it.Count,it.Name }; break;
            case "plugin": plan.Detail = it.LoaderOn ? "agentConsentModPlugin" : "agentConsentModPluginOff"; plan.Args = new object[]{ it.Name,from,it.Loader }; break;
            default: plan.Detail = "agentConsentModCopy"; plan.Args = new object[]{ it.Name,from }; break;
        }
        if (it.Replaces) plan.Notes.Add("modsReplaceBody");
        plan.Notes.Add("modsWarning");
        return plan;
    }
    static CliChanges.Plan TogglePlan(Cli.Request r,string home,Preferences prefs,out int code) {
        code = Cli.Ok;
        string name = r.Words[0];
        bool on = r.Sub == "enable";
        if (!Mods.ValidName(name)) { code = Cli.Fail(Cli.Usage,"bad_id","a mod's name: its file name, such as mod.dll or mod.asi (see \"mods list\")"); return null; }
        var named = Rows(prefs).Where(x => Files.Names.Equals(x.Name,name)).ToList();
        if (named.Count > 1) named.RemoveAll(x => x.Path == null && x.Listed == null);
        if (named.Count > 1) { code = Say("several mods are called " + name + " (" + String.Join(", ",named.Select(x => FolderOf(x.Path ?? x.Listed))) + "): choose the one you want in the Mods tab"); return null; }
        var row = named.FirstOrDefault();
        if (row == null || on && !row.Found) { code = Cli.Fail(Cli.NoGame,"not_found","no mod " + name + (on ? " in the mods folder" : "") + " (see \"mods list\")","missing.mod"); return null; }
        if (on == row.On && !(on && row.Hook && !(prefs.scriptHooks ?? new List<string>()).Contains(row.Path,Files.Names))) return new CliChanges.Plan { Nothing = true, Data = row };
        string why = !on ? null : row.Kind == DllKind.Plugin ? Words.T("modsAsi",row.Loader) : row.Kind == DllKind.Narrow ? Words.T("modsNarrow") : row.Kind == DllKind.Wrong ? Words.T("modsBroken")
            : row.Hook && (prefs.scriptHooks ?? new List<string>()).Count >= Mods.HookLimit ? Words.T("scriptHooksFull",Mods.HookLimit) : null;
        if (why != null) { code = Say(row.Name + ": " + why); return null; }
        if (Held(home,out code)) return null;
        return new CliChanges.Plan { Kind = on ? "mod-on" : "mod-off", Detail = "agentConsentMod", Args = new object[]{ row.Name }, Data = row,
            Seal = CliChanges.Hash("mod\n" + row.Name + "\n" + row.Path + "\n" + on + "\n" + Lists(prefs)) };
    }

    internal static int Nothing(Cli.Request r,Preferences prefs,CliChanges.Plan plan) {
        var it = plan.Data as Adding;
        if (it != null) { Cli.Say("result",AddJson(it,prefs,false,false),AddWords(it)); return Cli.Ok; }
        bool on = r.Sub == "enable";
        Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","mods"}, {"name",r.Words[0]}, {"enabled",on}, {"changed",false} },r.Words[0] + " is already " + (on ? "on." : "off."));
        return Cli.Ok;
    }
    static int Write(Preferences fresh,string home) {
        try { fresh.Write(home); return Cli.Ok; }
        catch (Exception e) { if (!Unread(e)) throw; return Cli.Fail(Cli.Failed,null,"the launcher's settings could not be written: " + Reason(home,e)); }
    }
    internal static int Run(Cli.Request r,string home,CliChanges.Plan plan) {
        Preferences fresh;
        try { fresh = Preferences.Load(home); } catch (Problem e) { return Cli.Fail(Cli.Refused,null,Words.Error(e)); }
        if (fresh.mods == null) fresh.mods = new List<string>();
        if (fresh.scriptHooks == null) fresh.scriptHooks = new List<string>();
        if (fresh.scriptHooksOff == null) fresh.scriptHooksOff = new List<string>();
        return r.Sub == "add" ? Add(home,fresh,(Adding)plan.Data) : Toggle(home,fresh,(Row)plan.Data,r.Sub == "enable");
    }
    static bool SetHook(Preferences fresh,string name,string path,bool on,out int code) {
        code = Cli.Ok;
        try { Mods.ToggleHook(fresh.scriptHooks,fresh.scriptHooksOff,path,on); } catch (Problem e) { code = Say(Words.Error(e)); return false; }
        if (Files.Names.Equals(Path.GetDirectoryName(path),Home)) Mods.Toggle(fresh.mods,name,false);
        return true;
    }
    static int Toggle(string home,Preferences fresh,Row row,bool on) {
        int code;
        if (!row.Hook) Mods.Toggle(fresh.mods,row.Name,on);
        else if (!SetHook(fresh,row.Name,row.Listed ?? row.Path,on,out code)) return code;
        if ((code = Write(fresh,home)) != Cli.Ok) return code;
        Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","mods"}, {"name",row.Name}, {"enabled",on} },(on ? "Turned on " : "Turned off ") + row.Name + " (from the next start).");
        return Cli.Ok;
    }

    sealed class Changed : IOException { internal Changed(string name) : base(name + " changed after you were asked: nothing installed") {} }
    static void Copy(string from,string to,string sha) {
        File.Copy(from,to);
        File.SetAttributes(to,FileAttributes.Normal);
        if (Updater.HashFile(to) != sha) throw new Changed(Path.GetFileName(from));
    }
    static string Put(string mods,string from,string to,string sha) {
        string folder = Path.GetDirectoryName(to), made = Files.Unique(folder), removed = Path.Combine(mods,RemovedName), aside = null;
        Files.NoLinks(folder); Files.NoLinks(removed); Directory.CreateDirectory(folder);
        try {
            Copy(from,made,sha);
            if (File.Exists(to)) aside = Mods.SetAside(removed,to);
            try { Files.Publish(made,to); } catch { if (aside != null) File.Move(aside,to); throw; }
        } finally { File.Delete(made); }
        return aside;
    }
    static void PutFolder(string mods,Adding it) {
        Files.NoLinks(mods); Directory.CreateDirectory(mods);
        string made = Files.Unique(mods);
        try {
            foreach (string inner in it.Folders) Directory.CreateDirectory(made + inner.Substring(it.From.Length));
            foreach (var copy in it.Copies) {
                string to = made + copy.Key.Substring(it.From.Length);
                Directory.CreateDirectory(Path.GetDirectoryName(to));
                Copy(copy.Key,to,copy.Value);
            }
            Files.MoveFolder(made,it.To);
        } finally { if (Directory.Exists(made)) Directory.Delete(made,true); }
    }
    static int Add(string home,Preferences fresh,Adding it) {
        string mods = Home, aside = null;
        try {
            if (it.Action == "copy_folder") PutFolder(mods,it);
            else if (it.Copies.Count > 0) aside = Put(mods,it.Copies[0].Key,it.To,it.Copies[0].Value);
        } catch (Changed e) { return Cli.Fail(Cli.Consent,"consent_refused",e.Message); }
        catch (Problem e) { return Cli.Fail(Cli.Refused,"outside_root",Words.Error(e)); }
        catch (Exception e) { if (!Unread(e)) throw; return Cli.Fail(Cli.Failed,null,"the mod could not be copied: " + Reason(home,e)); }
        int code;
        if (it.Hook != null) { if (!SetHook(fresh,it.Name,it.Hook,true,out code)) return code; }
        else {
            foreach (var hooks in new[]{ fresh.scriptHooks,fresh.scriptHooksOff }) hooks.RemoveAll(p => Files.Names.Equals(p,it.To));
            if (it.Loader == null) Mods.Toggle(fresh.mods,it.Name,true);
        }
        if ((code = Write(fresh,home)) != Cli.Ok) return code;
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Command line: mod added, " + it.Action + ", " + it.Name);
        var d = AddJson(it,fresh,false,true);
        d["set_aside"] = aside == null ? null : Product.Shown(aside);
        Cli.Say("result",d,AddWords(it) + " From the next start." + OwnWords(Own(fresh)) + Lacks(it));
        return Cli.Ok;
    }
}
}
