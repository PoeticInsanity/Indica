// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    static void NeedMods(bool ok,string what) { if (!ok) throw new InvalidOperationException("mods on disk: " + what); }

    internal static void ModsWatchChecks(string root) {
        UiContext();
        string profile = Environment.GetEnvironmentVariable("COROQ_PROFILE_DIR");
        bool still = Motion.Still;
        try {
            Motion.Still = true;
            foreach (string scope in new[]{"common","own"}) {
                string folder = Directory.CreateDirectory(Path.Combine(root,scope)).FullName;
                Environment.SetEnvironmentVariable("COROQ_PROFILE_DIR",folder);
                NeedMods(Product.ProfileDir == folder && Mods.Folders().Single() == Path.Combine(folder,"Local","Indica","mods"),"a profile of its own");
                var p = new Preferences { onboarded = true, lastVersion = Product.Version, language = "fr", data = Path.Combine(folder,"data"), cache = Path.Combine(folder,"cache") };
                var shell = ShellIn(Directory.CreateDirectory(Path.Combine(folder,"settings")).FullName,p);
                try { shell.CheckModsOnDisk(scope,Directory.CreateDirectory(Path.Combine(folder,"downloads")).FullName); }
                finally { shell.Close(); }
                Console.WriteLine("mods on disk: " + scope + " list: a file put in the folder appears off, files added are on, replaced ones kept, order, removal and return checked");
            }
            CheckModsLayout(root);
        } finally {
            Motion.Still = still;
            Environment.SetEnvironmentVariable("COROQ_PROFILE_DIR",profile);
        }
    }

    void CheckModsOnDisk(string scope,string downloads) {
        bool own = scope == "own";
        var game = new GameEntry { title = "Sample", path = Path.Combine(home,"Sample","Sample.exe"), ownMods = own, mods = new List<string>(), scriptHooks = new List<string>(), scriptHooksOff = new List<string>() };
        prefs.library.Add(game);
        var other = own ? prefs.mods : game.mods;
        var kept = new[]{"second.dll","before.dll"};
        other.AddRange(kept);
        view = new Size(960,1500);
        detailsTab = "mods";
        Go("details",game);
        Func<string,CheckBox> toggle = name => LogicalAll<CheckBox>(stage).SingleOrDefault(c => NameOf(c) == name);
        Action<CheckBox> click = box => { box.IsChecked = box.IsChecked != true; box.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent)); };
        Func<string,ModEntry> entry = file => ModEntries(game).Single(m => m.File == file);
        Action aside = delegate { NeedMods(other.SequenceEqual(kept) && page == "details" && detailsTab == "mods" && current == game,scope + ": the other list and the page left as they were"); };
        NeedMods(LogicalTexts(stage).Contains(T("modsEmptyTitle")) && LogicalTexts(stage).Contains(T("modsWarning")),scope + ": the empty page and its warning");

        string first = Path.Combine(Directory.CreateDirectory(ModsFolder).FullName,"first.dll");
        RenderPage(false);
        File.WriteAllBytes(first,ModFilesChecks.Mod);
        Pump(() => toggle("first.dll") != null,6000);
        NeedMods(toggle("first.dll") != null,scope + ": a file put in the folder appears by itself");
        NeedMods(toggle("first.dll").IsChecked == false && toggle("first.dll").IsEnabled && ModList(game).Count == 0,scope + ": a file put in the folder is off");
        aside();
        click(toggle("first.dll"));
        NeedMods(ModList(game).SequenceEqual(new[]{"first.dll"}) && toggle("first.dll").IsChecked == true,scope + ": turned on");
        aside();

        Func<string,byte[],string> made = (name,image) => { string path = Path.Combine(downloads,name); File.WriteAllBytes(path,image); return path; };
        string hook = made("camera hook.dll",ModFilesChecks.Hook);
        AddMods(new[]{ made("lights.dll",ModFilesChecks.Mod), hook });
        NeedMods(ModList(game).SequenceEqual(new[]{"first.dll","lights.dll"}) && File.Exists(Path.Combine(ModsFolder,"lights.dll")),scope + ": an added mod is copied and on");
        NeedMods(HookList(game).SequenceEqual(new[]{hook}) && !File.Exists(Path.Combine(ModsFolder,"camera hook.dll")) && entry("camera hook.dll").Hook,scope + ": a script hook is told from its exports and stays where it is");
        NeedMods(ModEntries(game).Select(m => m.File).SequenceEqual(new[]{"first.dll","lights.dll","camera hook.dll"}),scope + ": mods first, then script hooks, as they load");
        aside();

        var refused = new[]{ made("old.dll",ModFilesChecks.Library(0x14C,0x10B,0x2102)), made("notes.dll",new byte[64]), made("script.lua",ModFilesChecks.Mod) };
        toastHost.Children.Clear();
        AddMods(refused);
        var said = LogicalTexts(toastHost).ToList();
        NeedMods(said.Contains(T("modsNotAdded")) && said.Any(s => s == String.Join("\n",new[]{ T("modsRefusal","old.dll",T("modsNarrow")), T("modsRefusal","notes.dll",T("modsBroken")), T("modsRefusal","script.lua",T("modsNotDll")) })) && ModList(game).Count == 2,
            scope + ": what cannot load is refused with its reason (" + String.Join(" | ",said) + ")");

        MoveMod(game,entry("lights.dll"),0);
        NeedMods(ModList(game).SequenceEqual(new[]{"lights.dll","first.dll"}),scope + ": moved up");
        MoveMod(game,entry("lights.dll"),5);
        NeedMods(ModList(game).SequenceEqual(new[]{"lights.dll","first.dll"}),scope + ": no place past the last");
        click(toggle("camera hook.dll"));
        NeedMods(HookList(game).Count == 0 && HooksOff(game).SequenceEqual(new[]{hook}) && toggle("camera hook.dll").IsChecked == false,scope + ": a script hook turned off stays in the list");
        click(toggle("camera hook.dll"));
        NeedMods(HookList(game).SequenceEqual(new[]{hook}) && HooksOff(game).Count == 0,scope + ": and on again");

        byte[] newer = ModFilesChecks.Library(0x8664,0x20B,0x2022,"DllMain","Tick","Draw");
        AddMods(new[]{ made("lights.dll",newer) });
        NeedMods(File.ReadAllBytes(Path.Combine(ModsFolder,"lights.dll")).SequenceEqual(ModFilesChecks.Mod),scope + ": a file of the same name waits for the answer");
        Answer(T("modsReplace"));
        NeedMods(File.ReadAllBytes(Path.Combine(ModsFolder,"lights.dll")).SequenceEqual(newer) && File.ReadAllBytes(Path.Combine(RemovedFolder,"lights.dll")).SequenceEqual(ModFilesChecks.Mod)
            && ModList(game).SequenceEqual(new[]{"lights.dll","first.dll"}),scope + ": the earlier file goes to the removed mods, the order stays");

        string held = made("lights.dll",ModFilesChecks.Mod);
        int removed = Directory.GetFiles(RemovedFolder).Length;
        toastHost.Children.Clear();
        AddMods(new[]{ held, made("late.dll",ModFilesChecks.Mod) });
        using (File.Open(held,FileMode.Open,FileAccess.ReadWrite,FileShare.None)) Answer(T("modsReplace"));
        NeedMods(File.ReadAllBytes(Path.Combine(ModsFolder,"lights.dll")).SequenceEqual(newer) && Directory.GetFiles(RemovedFolder).Length == removed && Directory.GetFiles(ModsFolder,".indica-*").Length == 0,
            scope + ": a copy that fails leaves the mod in place");
        settingsTail.GetAwaiter().GetResult();
        NeedMods(ModList(game).SequenceEqual(new[]{"lights.dll","first.dll","late.dll"}) && File.ReadAllText(Path.Combine(home,"settings")).Contains("late.dll") && toggle("late.dll") != null,
            scope + ": the others are added, saved and shown");
        NeedMods(LogicalTexts(toastHost).Any(s => s.StartsWith(T("modsRefusal","lights.dll",""),StringComparison.Ordinal)),scope + ": the one that was not added is named");
        RemoveMod(game,entry("late.dll")); Answer(T("modsRemove").TrimEnd('…'));

        RemoveMod(game,entry("first.dll")); Answer(T("modsRemove").TrimEnd('…'));
        NeedMods(!File.Exists(first) && File.Exists(Path.Combine(RemovedFolder,"first.dll")) && !ModList(game).Contains("first.dll"),scope + ": removed, nothing deleted");
        RestoreMod(RemovedMods().Single(m => m.Name == "first.dll"));
        NeedMods(File.Exists(first) && toggle("first.dll").IsChecked == false,scope + ": put back, off");
        RemoveMod(game,entry("camera hook.dll")); Answer(T("modsRemove").TrimEnd('…'));
        NeedMods(HookList(game).Count == 0 && HooksOff(game).Count == 0 && File.Exists(hook),scope + ": a removed script hook leaves the list, its file stays");
        string near = Path.Combine(ModsFolder,"near hook.dll");
        File.WriteAllBytes(near,ModFilesChecks.Hook);
        HookList(game).Add(near); (own ? prefs.scriptHooksOff : (game.scriptHooksOff = new List<string>())).Add(near);
        RenderPage(false);
        RemoveMod(game,entry("near hook.dll")); Answer(T("modsRemove").TrimEnd('…'));
        NeedMods(!File.Exists(near) && File.Exists(Path.Combine(RemovedFolder,"near hook.dll")) && ModEntries(game).All(m => m.File != "near hook.dll")
            && !prefs.scriptHooksOff.Concat(game.scriptHooksOff).Contains(near),scope + ": a script hook in the mods folder goes at the first Remove");
        aside();

        string log = Path.Combine(home,"session.log");
        File.WriteAllText(log,"mod            \"" + Path.Combine(ModsFolder,"lights.dll").Replace(@"\",@"\\") + "\" refused: The specified module could not be found. (os error 126)\n");
        var trouble = ModTrouble(entry("lights.dll"),LastSessionLoads());
        NeedMods(trouble != null && trouble.Text == T("modsStateRefused",T("modsWhyLibrary")),scope + ": why it did not load, in plain words");
        var whys = new Dictionary<string,string> { {"refused: file missing from mods folder","modsWhyGone"}, {"refused: %1 is not a valid Win32 application. (os error 193)","modsWhyKind"},
            {"refused: (os error 1114)","modsWhyStart"}, {"refused: Access is denied. (os error 5)","modsWhyBlocked"}, {"refused: mapped-title callback returned 3","modsWhyItself"},
            {"refused: missing mapped-title callback","modsWhyNotHook"}, {"refused: something else (os error 1255)",null}, {"",null} };
        foreach (var why in whys) NeedMods(ModLoads.Why(why.Key) == why.Value,"the reason of " + why.Key);
        CheckScriptsOnDisk(scope + ": ",game,made,toggle);
        aside();
    }
    void CheckScriptsOnDisk(string scope,GameEntry game,Func<string,byte[],string> made,Func<string,CheckBox> toggle) {
        Func<string,ModEntry> entry = file => ModEntries(game).Single(m => m.File == file);
        Func<string> drawn = () => String.Join(" ",ModEntries(game).Where(m => m.On).Select(m => m.File));
        Action<string,string> order = (wanted,what) => NeedMods(drawn() == wanted,scope + what + ": " + drawn());
        string pad = made("pad.asi",ModFilesChecks.Hook), start = made("start.dll",ModFilesChecks.Hook);
        AddMods(new[]{ made("walk.asi",ModFilesChecks.Mod), pad, made("Aerial.ASI",ModFilesChecks.Mod), start });
        NeedMods(new[]{"walk.asi","Aerial.ASI"}.All(n => File.Exists(Path.Combine(ModsFolder,n)) && toggle(n).IsChecked == true && !entry(n).Hook),scope + "an added .asi is copied and on, like a .dll");
        NeedMods(HookList(game).SequenceEqual(new[]{pad,start}) && !File.Exists(Path.Combine(ModsFolder,"pad.asi")) && entry("pad.asi").Hook,scope + "an .asi that receives the game is a script hook");
        AddMods(new[]{ made("zoom.dll",ModFilesChecks.Mod) });
        order("lights.dll zoom.dll pad.asi start.dll walk.asi Aerial.ASI","shown as they load, the .dll, the script hooks, then the .asi");
        MoveMod(game,entry("Aerial.ASI"),0); MoveMod(game,entry("zoom.dll"),0); MoveMod(game,entry("start.dll"),0);
        order("zoom.dll lights.dll start.dll pad.asi Aerial.ASI walk.asi","each moved among its own");
        MoveMod(game,entry("Aerial.ASI"),-1); MoveMod(game,entry("lights.dll"),2); MoveMod(game,entry("walk.asi"),2);
        order("zoom.dll lights.dll start.dll pad.asi Aerial.ASI walk.asi","none leaves its own");
        NeedMods(new[]{"lights.dll","pad.asi","walk.asi"}.All(n => entry(n).At == 1 && entry(n).Of == 2),scope + "the places counted among its own");
        NeedMods(Mods.List(prefs.For(game).mods) == "zoom.dll;lights.dll;Aerial.ASI;walk.asi",scope + "what the engine gets: " + Mods.List(prefs.For(game).mods));

        toastHost.Children.Clear();
        AddMods(ModFilesChecks.Loaders.Keys.Select(export => made(export + ".asi",ModFilesChecks.Plugin(export))).Concat(new[]{ made("narrow.asi",ModFilesChecks.Library(0x14C,0x10B,0x2102)) }).ToArray());
        string refused = String.Join("\n",ModFilesChecks.Loaders.Select(l => T("modsRefusal",l.Key + ".asi",T("modsAsi",l.Value))).Concat(new[]{ T("modsRefusal","narrow.asi",T("modsNarrow")) }));
        NeedMods(LogicalTexts(toastHost).Contains(refused) && !File.Exists(Path.Combine(ModsFolder,"narrow.asi")),scope + "an .asi that its own loader has to start is refused, with the loader's name: " + String.Join(" | ",LogicalTexts(toastHost)));
        order("zoom.dll lights.dll start.dll pad.asi Aerial.ASI walk.asi","nothing refused is added");
        string byHand = Path.Combine(ModsFolder,"by hand.asi");
        File.WriteAllBytes(byHand,ModFilesChecks.Plugin("shvi_plugin_load")); RenderPage(false);
        NeedMods(!toggle("by hand.asi").IsEnabled && ModTrouble(entry("by hand.asi"),new Dictionary<string,LoadNote>()).Text == Cap(T("modsAsi","ScriptHook")),scope + "one put in the folder by hand cannot be turned on, and says why");
        File.Delete(byHand);

        AddMods(new[]{ made("walk.asi",ModFilesChecks.Mod) }); Answer(T("modsReplace"));
        RemoveMod(game,entry("walk.asi")); Answer(T("modsRemove").TrimEnd('…'));
        var gone = RemovedMods().Select(m => m.Name).Where(n => n.StartsWith("walk",StringComparison.Ordinal)).ToList();
        NeedMods(gone.Count >= 2 && gone.All(Mods.Script) && !ModList(game).Contains("walk.asi"),scope + "removed .asi files keep their name: " + String.Join(" ",gone));
        RestoreMod(RemovedMods().Single(m => m.Name == "walk.asi"));
        NeedMods(toggle("walk.asi").IsChecked == false,scope + "put back, off");

        const string absent = "refused: The specified module could not be found. (os error 126)";
        Func<string,string,string> said = (file,rest) => {
            File.WriteAllText(Path.Combine(home,"session.log"),"mod            \"" + Path.Combine(ModsFolder,file).Replace(@"\",@"\\") + "\" " + rest + "\n");
            var note = ModTrouble(entry(file),LastSessionLoads());
            return note == null ? null : note.Text;
        };
        Action<string,string,string> tells = (file,rest,wanted) => { string text = said(file,rest); NeedMods(text == (wanted == null ? null : T("modsStateRefused",wanted)),scope + file + " " + rest + ": " + (text ?? "nothing")); };
        tells("Aerial.ASI",absent + "; missing: Loader.dll",T("modsWhyLoader","Loader.dll"));
        tells("Aerial.ASI",absent + "; missing: Loader.dll, VCRUNTIME140.dll",T("modsWhyLoader",locale.Listed("Loader.dll","VCRUNTIME140.dll")));
        tells("Aerial.ASI",absent + "; missing: VCRUNTIME140.dll",T("modsWhyFiles","VCRUNTIME140.dll"));
        tells("zoom.dll",absent + "; missing: Loader.dll",T("modsWhyFiles","Loader.dll"));
        tells("Aerial.ASI",absent,T("modsWhyLibrary"));
        tells("Aerial.ASI",@"loaded already, from ""C:\\hooks\\plugins\\Aerial.ASI""",null);
        tells("Aerial.ASI",@"left to its loader, which has ""C:\\hooks\\plugins\\Aerial.ASI""",null);
        File.Delete(Path.Combine(home,"session.log"));
    }
    void Answer(string button) {
        Below<Button>(overlay).Concat(LogicalAll<Button>(overlay)).First(b => NameOf(b) == button).RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
    }

    static void CheckModsLayout(string home) {
        foreach (string lang in new[]{"fr","de","ru"}) foreach (double scale in new[]{1.0,1.5}) {
            var shell = new Shell(home,new Preferences { language = lang },true);
            try {
                shell.view = new Size(scale == 1 ? 1440 : 960,1500);
                foreach (string shot in new[]{"mods","mods-empty"}) {
                    Demo.Fill(shell.prefs);
                    shell.ModShot(shot,false); shell.Draw(); shell.RenderPage(false);
                    VisualTreeHelper.SetRootDpi(shell.root,new DpiScale(scale,scale));
                    shell.root.Measure(shell.view); shell.root.Arrange(new Rect(shell.view)); shell.root.UpdateLayout();
                    var buttons = Below<ButtonBase>(shell.stage).Where(b => VisibleInLayout(b)).ToList();
                    NeedMods(buttons.Count > 2 && buttons.All(b => new Rect(shell.stage.RenderSize).Contains(b.TransformToAncestor(shell.stage).TransformBounds(new Rect(b.RenderSize)))),
                        lang + " at " + scale + ": " + shot + ", a button past the page");
                }
            } finally { shell.Close(); }
        }
    }
}
}
