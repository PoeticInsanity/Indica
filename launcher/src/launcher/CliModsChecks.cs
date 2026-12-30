// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal static partial class AgentsMcpChecks {
    static string Sample(string file,byte[] image) { Directory.CreateDirectory(Path.GetDirectoryName(file)); File.WriteAllBytes(file,image); return file; }
    static List<string> Words(object list) { return ((ArrayList)list).Cast<string>().ToList(); }
    static Dictionary<string,object> Checked(string home,string path) {
        int code = Run(AgentReq("mods","check",path),home);
        Need(code == Cli.Ok && Events("mod_file").Count == 1,"mods check " + Path.GetFileName(path) + ": code " + code + ", " + Events("mod_file").Count + " files");
        return Events("mod_file")[0];
    }
    static void ModReads(string root,string home) {
        string place = Path.Combine(root,"mod-reads"), mods = Directory.CreateDirectory(Path.Combine(place,"mods")).FullName, got = Path.Combine(place,"got","light mod");
        var folders = CliExtras.ModFolders;
        CliExtras.ModFolders = () => new[]{ mods };
        Func<string,string> at = name => Path.Combine(got,name);
        Sample(at("beside.dll"),ModFilesChecks.Mod);
        var needs = new[]{"KERNEL32.dll","api-ms-win-crt-heap-l1-1-0.dll","beside.dll","coroq-absent-1.dll","dxgi.dll"};
        var mod = Checked(home,Sample(at("light.dll"),ModFilesChecks.Needing(needs,"about ImGui","DllMain")));
        Need(mod["kind"] as string == "mod" && (bool)mod["loads"] && mod["place"] as string == "mods" && mod["loader"] == null && !(bool)mod["windows_name"] && !(bool)mod["enabled"] && !(bool)mod["in_mods_folder"],
            "mods check: a plain mod");
        Need(Words(mod["needs"]).SequenceEqual(new[]{"coroq-absent-1.dll"}),"mods check: what is not on this PC, its own folder and Windows counted (" + String.Join(" ",Words(mod["needs"])) + ")");
        Need(Words(mod["draws"]).SequenceEqual(new[]{"imports dxgi.dll","holds the text imgui"}) && (mod["say"] as string).Contains("draw over the game"),"mods check: the signs that it draws (" + String.Join(" ",Words(mod["draws"])) + ")");
        var script = Checked(home,Sample(at("walk.asi"),ModFilesChecks.Needing(new[]{"ViceHook.dll"},"","DllMain")));
        Need(script["kind"] as string == "script" && script["loader"] as string == "ViceHook" && !(bool)script["loader_installed"] && script["place"] as string == "loader" && script["folder"] == null,
            "mods check: a script made for a loader that is not here");
        foreach (var known in ModFilesChecks.Loaders) {
            var plugin = Checked(home,Sample(at(known.Value + ".asi"),ModFilesChecks.Plugin(known.Key)));
            Need(plugin["kind"] as string == "plugin" && plugin["loader"] as string == known.Value && !(bool)plugin["loads"],"mods check: " + known.Value + " has to start it");
        }
        var hook = Checked(home,Sample(at("pad.dll"),ModFilesChecks.Hook));
        Need(hook["kind"] as string == "hook" && hook["entry"] as string == ModFacts.OwnEntry && hook["place"] as string == "own_folder" && !(hook["say"] as string).Contains("another launcher"),"mods check: a script hook");
        var other = Checked(home,Sample(at("other.dll"),ModFilesChecks.Library(0x8664,0x20B,0x2022,"other_on_title_mapped")));
        Need(other["kind"] as string == "hook" && other["entry"] as string == "other_on_title_mapped" && (other["say"] as string).Contains("another launcher"),"mods check: an entry point under another name is said");
        File.Delete(at("other.dll"));
        Need(Checked(home,Sample(at("old.dll"),ModFilesChecks.Library(0x14C,0x10B,0x2102)))["kind"] as string == "not_64_bit" && Checked(home,Sample(at("cut.dll"),new byte[7]))["kind"] as string == "not_a_library","mods check: files that cannot load");
        Need((bool)Checked(home,Sample(at("xinput1_4.dll"),ModFilesChecks.Mod))["windows_name"],"mods check: the name of a Windows library");
        File.WriteAllText(at("readme.txt"),"x"); File.WriteAllText(at("setup.exe"),"x");
        Need(Run(AgentReq("mods","check",got),home) == Cli.Ok && Events("mod_file").Count == 8 && (bool)Result()["is_folder"] && (int)Result()["script_hooks"] == 1 && (int)Result()["other_files"] == 2
            && Words(Result()["programs"]).SequenceEqual(new[]{"setup.exe"}) && !(bool)Result()["cut"],"mods check: a folder, its libraries one by one, the rest counted (" + Events("mod_file").Count + ")");
        Need(Events("mod_file").All(f => ModFacts.Read(at(f["file"] as string)).Word == f["kind"] as string),"mods check: each file by its own name");
        foreach (string bad in new[]{ got + "\u202Elld.dll", "light.dll", @"\\server\share\light.dll", @"C:\a\..\light.dll", @"C:\light.dll:stream", @"%TEMP%\light.dll" })
            Need(Run(AgentReq("mods","check",bad),home) == Cli.Usage && Cli.LastReason == "bad_id","mods check: not a place of this PC: " + bad);
        Need(Run(AgentReq("mods","check",at("readme.txt")),home) == Cli.Refused && Run(AgentReq("mods","check",at("nothing.txt")),home) == Cli.Refused,"mods check: other files refused, there or not");
        Need(Run(AgentReq("mods","check",at("ghost.dll")),home) == Cli.NoGame && Cli.LastReason == "not_found","mods check: no such file");
        File.WriteAllText(at("light.zip"),"x");
        Need(Run(AgentReq("mods","check",at("light.zip")),home) == Cli.Refused && Run(AgentReq("mods","check",at("nothing.7z")),home) == Cli.Refused,"mods check: an archive is never opened");
        File.Delete(at("light.zip"));
        CliMods.DriveProbe = drive => DriveType.Network;
        try { Need(Run(AgentReq("mods","check",at("light.dll")),home) == Cli.Refused && Cli.LastReason == "outside_root","mods check: a network drive refused"); } finally { CliMods.DriveProbe = null; }

        Need(Run(AgentReq("mods","add",at("light.dll"),"--dry-run"),home) == Cli.Ok && Result()["action"] as string == "copy" && (bool)Result()["dry_run"] && !(bool)Result()["applied"] && Result()["blocked"] == null
            && Directory.GetFileSystemEntries(mods).Length == 0,"mods add --dry-run: the plan, nothing written");
        AgentStore.SayHolder(home,"window","idle",null,"library");
        Need(Run(AgentReq("mods","add",at("light.dll"),"--dry-run"),home) == Cli.Ok && Result()["blocked"] as string == "window_busy","mods add --dry-run: what stands in the way");
        AgentStore.ForgetHolder(home);

        Sample(Path.Combine(mods,"light.dll"),ModFilesChecks.Mod); Sample(Path.Combine(mods,"walk.asi"),ModFilesChecks.Mod); Sample(Path.Combine(mods,"late.dll"),ModFilesChecks.Mod); Sample(Path.Combine(mods,"idle.dll"),ModFilesChecks.Mod);
        var prefs = Preferences.Load(home);
        prefs.mods = new List<string>{ "light.dll","late.dll","walk.asi" }; prefs.scriptHooks = new List<string>{ at("pad.dll") };
        prefs.Write(home);
        Need(Run(AgentReq("mods","status"),home) == Cli.Ok && Events("mod_state").Where(m => m["name"] as string != "idle.dll").All(m => m["state"] as string == "not_in_last_start") && Result()["last_start"] == null,"mods status before any game");
        Func<string,string> quoted = file => "\"" + file.Replace(@"\",@"\\") + "\"";
        File.WriteAllLines(Path.Combine(home,"session.log"),new[]{ "engine 1.0 at 2026-12-25T18:04:05Z",
            "mod            " + quoted(Path.Combine(mods,"light.dll")) + " refused: The specified module could not be found. (os error 126); missing: coroq-absent-1.dll",
            "host dll       " + quoted(at("pad.dll")) + " loaded",
            "mod            " + quoted(Path.Combine(mods,"walk.asi")) + " left to its loader, which has " + quoted(at(@"plugins\walk.asi")),
            "mod            \"gone.dll\" refused: file missing from mods folder" });
        Need(Run(AgentReq("mods","status"),home) == Cli.Ok && Result()["last_start"] as string == "2026-12-25T18:04:05Z" && !(bool)Result()["running"] && (int)Result()["loaded"] == 2 && (int)Result()["failed"] == 2,"mods status: the last game's own lines");
        var states = Events("mod_state").ToDictionary(m => m["name"] as string);
        Need(states["light.dll"]["state"] as string == "failed" && Words(states["light.dll"]["needs"]).SequenceEqual(new[]{"coroq-absent-1.dll"}) && (states["light.dll"]["why"] as string).Contains("coroq-absent-1.dll")
            && states["pad.dll"]["state"] as string == "loaded" && states["pad.dll"]["kind"] as string == "hook" && states["walk.asi"]["state"] as string == "left_to_loader" && states["late.dll"]["state"] as string == "not_in_last_start"
            && states["idle.dll"]["state"] as string == "off" && states["gone.dll"]["state"] as string == "failed" && states["gone.dll"]["enabled"] == null,"mods status: each mod's own state");
        string log = Path.Combine(home,"session.log"), earlier = Path.Combine(home,"session-previous.log");
        using (new FileStream(log,FileMode.Open,FileAccess.Write,FileShare.Read | FileShare.Delete))
            Need(Run(AgentReq("mods","status"),home) == Cli.Ok && (int)Result()["loaded"] == 2 && (int)Result()["failed"] == 2,"mods status: read while the engine writes it");
        File.AppendAllText(log,"mod            \"odd<|>.dll\" refused: expected a .dll or .asi file name" + Environment.NewLine);
        Need(Run(AgentReq("mods","status"),home) == Cli.Ok && Events("mod_state").Any(m => (m["name"] as string).StartsWith("odd",StringComparison.Ordinal)),"mods status: a name no file can have");
        string began = "build          sample (0)\r\nengine 1.0 at 2026-12-25T18:04:05Z\r\nmod            " + quoted(Path.Combine(mods,"light.dll")) + " loaded\r\n";
        File.WriteAllText(earlier,began + new string('.',(int)ModLoads.Part - began.Length)); File.WriteAllText(log,"frame 2026-12-25T20:04:05Z" + Environment.NewLine);
        Need(new FileInfo(earlier).Length == ModLoads.Part && Run(AgentReq("mods","status"),home) == Cli.Ok && Events("mod_state").Single(m => m["name"] as string == "light.dll")["state"] as string == "loaded" && Result()["last_start"] as string == "2026-12-25T18:04:05Z",
            "mods status: a long game's log goes on in a second file");
        File.WriteAllText(earlier,new string('.',(int)ModLoads.Part));
        Need(Run(AgentReq("mods","status"),home) == Cli.Ok && Events("mod_state").Where(m => m["enabled"] as bool? == true).All(m => m["state"] as string == "unknown") && Result()["last_start"] == null,"mods status: the start of the log is gone, and it says so");
        prefs.sessionLog = false; prefs.Write(home);
        Need(Run(AgentReq("mods","status"),home) == Cli.Ok && !(bool)Result()["session_log"],"mods status: the session log is off, what it says is older");
        prefs.sessionLog = true; prefs.Write(home);
        Need(Run(AgentReq("mods","status"),home) == Cli.Ok && (bool)Result()["session_log"],"mods status: the session log is on");
        File.WriteAllText(earlier,began); File.Delete(log);
        Need(Run(AgentReq("mods","list"),home) == Cli.Ok && Events("mod").Select(m => m["name"] as string).SequenceEqual(new[]{"light.dll","late.dll","pad.dll","walk.asi","idle.dll"})
            && Events("mod")[2]["kind"] as string == "hook","mods list: as they load, the script hooks among them");
        foreach (var said in new[]{ "mods.mod", "mods.mod_file", "mods.mod_state", "mods.add" }) Need(((Dictionary<string,object>)CliInfo.SchemaDoc()["events"]).ContainsKey(said),"the schema: " + said);
        CliExtras.ModFolders = folders;
    }

    [System.Runtime.InteropServices.DllImport("kernel32.dll",CharSet = System.Runtime.InteropServices.CharSet.Unicode)] static extern uint GetShortPathName(string path,System.Text.StringBuilder into,uint size);
    static string ShortName(string path,Action make) {
        make();
        var into = new System.Text.StringBuilder(1024);
        return GetShortPathName(path,into,1024) == 0 ? path : Path.Combine(Path.GetDirectoryName(path),Path.GetFileName(into.ToString()));
    }
    static void ModChanges(string root,string home) {
        string place = Path.Combine(root,"mod-changes"), mods = Directory.CreateDirectory(Path.Combine(place,"mods")).FullName, got = Path.Combine(place,"got");
        var folders = CliExtras.ModFolders;
        var consent = AgentPolicy.ConsentProbe;
        CliExtras.ModFolders = () => new[]{ mods };
        var clean = Preferences.Load(home); clean.mods = new List<string>(); clean.scriptHooks = new List<string>(); clean.scriptHooksOff = new List<string>(); clean.Write(home);
        AgentPolicy.Ask asked = null;
        string answer = "refused";
        Action during = null;
        AgentPolicy.ConsentProbe = ask => { asked = ask; if (during != null) during(); return answer; };
        Func<int> temporary = () => Directory.GetFileSystemEntries(mods,".indica-*").Length;
        Func<string[],int> run = words => { asked = null; return Run(AgentReq(new[]{"mods"}.Concat(words).ToArray()),home); };

        string light = Sample(Path.Combine(got,"light.dll"),ModFilesChecks.Mod), kept = Path.Combine(mods,"light.dll");
        Need(run(new[]{"add",light}) == Cli.Consent && asked.Kind == "mod-add" && asked.DetailKey == "agentConsentModCopy" && asked.Notes.SequenceEqual(new[]{"modsWarning"}) && !File.Exists(kept) && Preferences.Load(home).mods.Count == 0,
            "mods add refused: nothing copied, nothing turned on");
        foreach (string code in Locale.Codes) {
            var said = AgentBanner.Lines(new Locale(code),asked);
            Need(said.Any(l => l.Contains("light.dll")) && said.Count >= 2 && said.All(l => l.IndexOf('{') < 0),"the question in " + code);
        }
        answer = "granted";
        Need(run(new[]{"add",light}) == Cli.Ok && (bool)Result()["applied"] && File.ReadAllBytes(kept).SequenceEqual(ModFilesChecks.Mod) && Preferences.Load(home).mods.SequenceEqual(new[]{"light.dll"}) && temporary() == 0,"mods add: copied, on");
        Need(run(new[]{"add",light}) == Cli.Ok && asked == null && Result()["action"] as string == "none","mods add: already there, nothing asked");
        Need(run(new[]{"disable","light.dll"}) == Cli.Ok && run(new[]{"add",light}) == Cli.Ok && Result()["action"] as string == "enable" && Preferences.Load(home).mods.Contains("light.dll"),"mods add: there but off, turned on");
        byte[] newer = ModFilesChecks.Needing(new[]{"KERNEL32.dll"},"newer","DllMain");
        File.WriteAllBytes(light,newer);
        Need(run(new[]{"add",light}) == Cli.Refused && asked == null && File.ReadAllBytes(kept).SequenceEqual(ModFilesChecks.Mod),"mods add: a different file of that name is never replaced in silence");
        Need(run(new[]{"add",light,"--replace"}) == Cli.Ok && asked.Notes.SequenceEqual(new[]{"modsReplaceBody","modsWarning"}) && File.ReadAllBytes(kept).SequenceEqual(newer)
            && File.ReadAllBytes(Path.Combine(mods,"removed","light.dll")).SequenceEqual(ModFilesChecks.Mod) && Result()["set_aside"] != null && temporary() == 0,"mods add --replace: the old file kept with the removed mods");

        string sky = Sample(Path.Combine(got,"sky.dll"),ModFilesChecks.Mod);
        during = () => File.WriteAllBytes(sky,newer);
        Need(run(new[]{"add",sky}) == Cli.Consent && !File.Exists(Path.Combine(mods,"sky.dll")) && !Preferences.Load(home).mods.Contains("sky.dll"),"mods add: the file changed after the question, nothing done");
        during = null;
        AgentStore.SayHolder(home,"window","idle",null,"library");
        Need(run(new[]{"add",sky}) == Cli.Busy && Cli.LastReason == "window_busy" && asked == null,"mods add with the window open: refused before the question");
        AgentStore.ForgetHolder(home);
        CliInfo.EnginesProbe = () => new List<int>{ 4242 };
        Need(run(new[]{"add",sky}) == Cli.Busy && Cli.LastReason == "engine_running" && asked == null,"mods add while a game runs: refused before the question");
        CliInfo.EnginesProbe = () => new List<int>();
        Need(run(new[]{"add",Sample(Path.Combine(got,"old.dll"),ModFilesChecks.Library(0x14C,0x10B,0x2102))}) == Cli.Refused && run(new[]{"add",Sample(Path.Combine(got,"cut.asi"),new byte[9])}) == Cli.Refused && asked == null,"mods add: files that cannot load");

        string script = Sample(Path.Combine(got,"cam.asi"),ModFilesChecks.Plugin("shvi_plugin_load")), born = Sample(Path.Combine(got,"born.asi"),ModFilesChecks.Needing(new[]{"ViceHook.dll"},"","DllMain"));
        Need(run(new[]{"add",script}) == Cli.Refused && run(new[]{"add",born}) == Cli.Refused && asked == null,"mods add: its loader first");
        string pack = Path.Combine(got,"ScriptHook");
        Sample(Path.Combine(pack,"shvi_core.dll"),ModFilesChecks.Hook); Sample(Path.Combine(pack,"ScriptHook_extra.dll"),ModFilesChecks.Mod); Sample(Path.Combine(pack,"plugins","own.asi"),ModFilesChecks.Hook);
        Directory.CreateDirectory(Path.Combine(pack,"scripts","empty"));
        File.WriteAllText(Path.Combine(pack,"scripthook.ini"),"x"); File.SetAttributes(Path.Combine(pack,"scripthook.ini"),FileAttributes.ReadOnly);
        string core = Path.Combine(mods,"ScriptHook","shvi_core.dll");
        Need(run(new[]{"add",pack,"--dry-run"}) == Cli.Ok && asked == null && Result()["action"] as string == "copy_folder" && (int)Result()["files"] == 4 && !Directory.Exists(Path.Combine(mods,"ScriptHook")),"mods add --dry-run: a loader's folder");
        Need(run(new[]{"add",pack}) == Cli.Ok && asked.DetailKey == "agentConsentModFolder" && File.Exists(core) && File.Exists(Path.Combine(mods,"ScriptHook","plugins","own.asi")) && Preferences.Load(home).scriptHooks.SequenceEqual(new[]{core})
            && temporary() == 0,"mods add: a loader's folder copied whole, its script hook on");
        Need(run(new[]{"add",pack}) == Cli.Refused && asked == null,"mods add: a loader's folder that is there already is left alone");
        Need(Directory.Exists(Path.Combine(mods,"ScriptHook","scripts","empty")),"mods add: the empty folders too");
        Need(run(new[]{"add",script}) == Cli.Ok && asked.DetailKey == "agentConsentModPlugin" && File.Exists(Path.Combine(mods,"ScriptHook","plugins","cam.asi")) && !Preferences.Load(home).mods.Contains("cam.asi"),"mods add: a script goes to its loader, which starts it");
        Need(run(new[]{"disable","shvi_core.dll"}) == Cli.Ok && Preferences.Load(home).scriptHooks.Count == 0 && Preferences.Load(home).scriptHooksOff.SequenceEqual(new[]{core})
            && run(new[]{"enable","shvi_core.dll"}) == Cli.Ok && Preferences.Load(home).scriptHooks.SequenceEqual(new[]{core}) && Preferences.Load(home).scriptHooksOff.Count == 0,"mods disable, enable: a script hook by its file's name");

        string evening = Sample(Path.Combine(got,"evening.asi"),ModFilesChecks.Plugin("shvi_plugin_load"));
        Need(run(new[]{"disable","shvi_core.dll"}) == Cli.Ok && run(new[]{"add",evening}) == Cli.Ok && asked.DetailKey == "agentConsentModPluginOff" && AgentBanner.Lines(new Locale("en"),asked).Any(l => l.Contains("ScriptHook is off"))
            && run(new[]{"enable","shvi_core.dll"}) == Cli.Ok,"mods add: a script whose loader is off, and the question says so");
        string lean = Sample(Path.Combine(got,"lean","lean.dll"),ModFilesChecks.Needing(new[]{"KERNEL32.dll","helper.dll"},"","DllMain"));
        Sample(Path.Combine(got,"lean","helper.dll"),ModFilesChecks.Mod);
        Need(Words(Checked(home,lean)["needs"]).Count == 0 && run(new[]{"add",lean,"--dry-run"}) == Cli.Ok && Words(Result()["needs"]).SequenceEqual(new[]{"helper.dll"}),"mods add --dry-run: a library left beside the first file is missing where the copy goes");
        answer = "refused";
        Need(run(new[]{"add",lean}) == Cli.Consent && Locale.Codes.All(code => AgentBanner.Lines(new Locale(code),asked).Any(l => l.Contains("helper.dll"))),"mods add: the question says what is missing");
        answer = "granted";

        string pad = Sample(Path.Combine(got,"pad","pad.dll"),ModFilesChecks.Hook);
        Need(run(new[]{"add",pad}) == Cli.Ok && asked.DetailKey == "agentConsentModUse" && Preferences.Load(home).scriptHooks.SequenceEqual(new[]{core,pad}) && !File.Exists(Path.Combine(mods,"pad.dll")),"mods add: a script hook is used where it is");
        Need(run(new[]{"add",got}) == Cli.Refused && run(new[]{"add",place}) == Cli.Refused && asked == null,"mods add: a folder of several script hooks, or one that holds the mods folder");
        string beside = Sample(Path.Combine(mods,"near.dll"),ModFilesChecks.Hook);
        Need(run(new[]{"enable","near.dll"}) == Cli.Ok && Preferences.Load(home).scriptHooks.Contains(beside) && !Preferences.Load(home).mods.Contains("near.dll"),"mods enable: a script hook of the mods folder is one, never a plain mod");
        string twin = Sample(Path.Combine(got,"twin","pad.dll"),ModFilesChecks.Hook);
        Need(run(new[]{"add",twin}) == Cli.Ok && Preferences.Load(home).scriptHooks.Contains(twin) && run(new[]{"disable","pad.dll"}) == Cli.Refused && asked == null && Preferences.Load(home).scriptHooks.Contains(pad),"mods disable: two script hooks of one name, none is picked for the player");
        string far = Sample(Path.Combine(got,"far","light.dll"),ModFilesChecks.Hook);
        Need(Preferences.Load(home).mods.Contains("light.dll") && run(new[]{"add",far}) == Cli.Ok && Preferences.Load(home).mods.Contains("light.dll"),"mods add: a script hook kept elsewhere leaves the mod of the same name on");
        string plain = Sample(Path.Combine(got,"plain","near.dll"),ModFilesChecks.Mod);
        Need(run(new[]{"add",plain,"--replace"}) == Cli.Ok && !Preferences.Load(home).scriptHooks.Contains(beside) && Preferences.Load(home).mods.Contains("near.dll") && File.ReadAllBytes(beside).SequenceEqual(ModFilesChecks.Mod),
            "mods add --replace: a plain mod in the place of a script hook");
        string outside = Directory.CreateDirectory(Path.Combine(place,"outside")).FullName, aside = Path.Combine(mods,"removed");
        Directory.Delete(aside,true);
        File.WriteAllBytes(light,ModFilesChecks.Mod);
        if (CliPromiseChecks.Junction(aside,outside)) {
            Need(run(new[]{"add",light,"--replace"}) == Cli.Refused && Cli.LastReason == "outside_root" && Directory.GetFileSystemEntries(outside).Length == 0 && File.ReadAllBytes(kept).SequenceEqual(newer) && temporary() == 0,
                "mods add --replace: the removed mods never go through a link");
            Directory.Delete(aside);
        } else Console.WriteLine("mods add: no junction made here, that case not run");
        Sample(Path.Combine(got,"semi","a;b","hook.dll"),ModFilesChecks.Hook);
        Need(run(new[]{"add",Path.Combine(got,"semi")}) == Cli.Refused && asked == null && !Directory.Exists(Path.Combine(mods,"semi")),"mods add: a semicolon on the way to a script hook");
        string wide = Path.Combine(got,"a rather long name for a loader"), brief = ShortName(wide,() => Sample(Path.Combine(wide,"wide_hook.dll"),ModFilesChecks.Hook));
        if (Files.Names.Equals(wide,brief)) Console.WriteLine("mods add: no short names on this disk, nothing to try");
        else Need(run(new[]{"add",brief}) == Cli.Ok && File.Exists(Path.Combine(mods,Path.GetFileName(wide),"wide_hook.dll")) && temporary() == 0,"mods add: a folder given by its short name (" + brief + ")");
        Sample(Path.Combine(mods,"narrow.dll"),ModFilesChecks.Library(0x14C,0x10B,0x2102));
        Need(run(new[]{"enable","narrow.dll"}) == Cli.Refused && asked == null,"mods enable: a file that cannot load");
        CliMods.OwnFolder = Path.Combine(place,"coroq");
        try {
            Sample(Path.Combine(place,"coroq","native","streamline","sl.sample.dll"),ModFilesChecks.Mod); Sample(Path.Combine(place,"coroq","native","msvcp140.dll"),ModFilesChecks.Mod);
            string posing = Sample(Path.Combine(got,"posing","SL.sample.dll"),ModFilesChecks.Mod);
            Need(run(new[]{"add",posing,"--replace"}) == Cli.Refused && asked == null && !File.Exists(Path.Combine(mods,"SL.sample.dll")),"mods add: never under the name of one of Coroq's own libraries");
            Need(Checked(home,posing)["place"] as string == "none" && (Checked(home,posing)["say"] as string).Contains("own libraries"),"mods check says so");
            Sample(Path.Combine(got,"posing","hook.dll"),ModFilesChecks.Hook);
            Need(run(new[]{"add",Path.Combine(got,"posing"),"--dry-run"}) == Cli.Refused,"mods add: nor inside a folder");
            File.Move(posing,Path.Combine(got,"posing","msvcp140.dll"));
            Need(run(new[]{"add",Path.Combine(got,"posing"),"--dry-run"}) == Cli.Ok,"mods add: the runtimes a script hook brings are its own");
        } finally { CliMods.OwnFolder = null; }
        string title = Path.Combine(place,"title","game.exe"), inside = Sample(Path.Combine(place,"title","engine.dll"),ModFilesChecks.Mod);
        File.WriteAllText(title,"x");
        var with = Preferences.Load(home); with.library.Add(new GameEntry { path = title, title = "Sample" }); with.Write(home);
        Need(StorageChoice.GameFolders(Preferences.Load(home)).Contains(Path.GetDirectoryName(title),Files.Names),"the sample game's folder is known");
        Need(run(new[]{"add",inside}) == Cli.Refused && run(new[]{"add",Path.GetDirectoryName(title)}) == Cli.Refused && asked == null && !File.Exists(Path.Combine(mods,"engine.dll")),"mods add: nothing is taken from a game's folder");
        Need(Checked(home,inside)["place"] as string == "none","mods check: a file of a game's folder");
        with.library.RemoveAll(g => g.path == title); with.Write(home);
        Need(File.ReadAllText(Path.Combine(AgentStore.Agent(home),AgentStore.AuditFile)).Contains("\"mods add\""),"mods add in the journal");
        File.SetAttributes(Path.Combine(pack,"scripthook.ini"),FileAttributes.Normal);
        CliExtras.ModFolders = folders; AgentPolicy.ConsentProbe = consent;
    }
}
}
