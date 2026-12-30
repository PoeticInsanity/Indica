// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void SkippedStartChecks(string root) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("skippedStart: " + what); };
        const long G = 1L << 30;
        Func<string,int,long,long,Hardware> pc = (name,vendor,vram,ram) => new Hardware { gpus = new[]{ new Gpu { name = name, vendor = vendor, vram = vram * G, fl12 = true, uma = false,
            sm66 = true, mesh = true, bindless = true, root11 = true, upload_heap = true, dxr = 11, probed = true, cpu_visible = vram * G } },
            physical = 8, logical = 16, ram = ram * G, available_ram = ram * G / 2, Build = "26100" };
        var pcs = new[]{ pc("NVIDIA GeForce RTX 2060",0x10de,6,16), pc("AMD Radeon RX 5600 XT",0x1002,6,16), pc("NVIDIA GeForce RTX 4060",0x10de,8,16),
            pc("Intel(R) Arc(TM) B580 Graphics",0x8086,12,32), pc("NVIDIA GeForce RTX 5080",0x10de,16,32) };
        int folders = 0;
        Func<string> folder = () => Directory.CreateDirectory(Path.Combine(root,"start " + ++folders)).FullName;
        Func<string,Preferences> own = home => new Preferences { language = "en", data = home + " data", cache = home + " cache" };
        Func<string,Preferences,Shell> open = (home,p) => { var shell = new Shell(home,p,false); shell.Draw(); return shell; };
        Func<Shell> first = () => {
            string home = folder();
            var shell = open(home,own(home));
            need(shell.page == "setup" && shell.prefs.adviceOwed && shell.hardware == null,"a first start opens on the first page, its card not read yet");
            return shell;
        };
        Func<Shell,GameEntry> add = shell => {
            var g = new GameEntry { path = Path.Combine(root,"game","title.exe"), console = shell.prefs.console };
            shell.prefs.library.Add(g); shell.setupGame = shell.current = g; shell.Persist();
            shell.TitleHome(g);
            return g;
        };
        Func<Shell,Preferences> saved = shell => { shell.SettingsSaved.GetAwaiter().GetResult(); return Preferences.Load(shell.home); };
        Func<Shell,Shell> again = shell => { var p = saved(shell); return open(shell.home,p); };
        Func<Shell,string> kept = shell => {
            var p = saved(shell);
            return "owed " + p.adviceOwed + ", " + p.console + ", stream " + p.streamBudget + " (table " + p.streamTuned + ", picked " + p.streamPicked + "), card "
                + p.cardBudget + ", preset " + p.firstPreset + "\ngames on " + String.Join(",",p.library.Select(x => x.console));
        };
        Func<Shell,string> state = shell => {
            var said = new List<string> { kept(shell) };
            foreach (string where in shell.AllSettingsHomes()) {
                var g = GraphicsSettings.Load(where);
                said.Add((where == shell.home ? "every game: " : "the game: ") + String.Join(" ",GraphicsSettings.Flat(g.Written()).Where(x => x.Value != null && !x.Key.StartsWith("updated_",StringComparison.Ordinal))
                    .OrderBy(x => x.Key,StringComparer.Ordinal).Select(x => x.Key + "=" + Files.Json.Serialize(x.Value))));
            }
            return String.Join("\n",said);
        };
        Func<Shell,string> picked = shell => String.Join("; ",shell.AllSettingsHomes().Where(where => !shell.LeftAlone(where)).Select(where => {
            var g = GraphicsSettings.Load(where);
            return (where == shell.home ? "every game" : "the game") + (g.ReadOnly ? " cannot be written" : "") + ", " + String.Join(" or ",shell.OwnWritings(shell.PcFor(g)).Select(written => String.Join(",",SettingsChanged.Between(g,written))));
        }));
        Action<Shell> skip = shell => { shell.Go("library"); need(shell.page == "library" && shell.prefs.onboarded,"the first start is left"); };
        Action<string,string,string> same = (is_,was,what) => {
            string[] a = is_.Split('\n',' '), b = was.Split('\n',' ');
            need(is_ == was,what + ": " + String.Join(" ",a.Except(b).Take(12)) + " instead of " + String.Join(" ",b.Except(a).Take(12)));
        };

        Action<Shell,Shell,string> alike = (shell,seen,what) => {
            same(kept(shell),kept(seen),what);
            string[] files = shell.AllSettingsHomes().ToArray(), was = seen.AllSettingsHomes().ToArray();
            need(files.Length == was.Length,what + ": " + files.Length + " files instead of " + was.Length);
            for (int i = 0; i < files.Length; i++) {
                GraphicsSettings g = GraphicsSettings.Load(files[i]), page = GraphicsSettings.Load(was[i]);
                var apart = SettingsChanged.Between(g,page).Where(key => key != GraphicsPresets.Record).ToList();
                need(apart.Count == 0 && g.HasRecommended(shell.Tuned) && page.HasRecommended(shell.Tuned),what + ", " + (i == 0 ? "every game: " : "the game: ") + String.Join(",",apart));
            }
        };

        var walked = new Dictionary<Hardware,Shell>();
        foreach (var h in pcs) {
            string card = h.Preferred.name;
            var shell = first();
            shell.hardware = h; add(shell);
            shell.Step(SetupIndex("pc"));
            need(!shell.prefs.adviceOwed && shell.prefs.console == shell.Tuned.Console && shell.prefs.streamBudget == shell.Tuned.StreamBudget,card + ": what its page writes, " + shell.prefs.console);
            shell.Step(SetupIndex("look")); shell.Step(SetupIndex("pc")); skip(shell);
            walked[h] = shell;

            shell = first();
            shell.hardware = h; add(shell);
            need(shell.NothingPicked,card + ", before its page, nothing is picked: " + picked(shell));
            skip(shell);
            alike(shell,walked[h],card + ", left before its page");
            need(!shell.AdviseSkipped(),card + ": given once");

            shell = first();
            shell.hardware = h; skip(shell); add(shell);
            alike(shell,walked[h],card + ", left at once, the game added after");

            shell = first();
            add(shell); skip(shell);
            need(shell.prefs.adviceOwed && saved(shell).adviceOwed && shell.prefs.console == "series-x" && !shell.AdviseSkipped(),card + " not read yet: nothing given, it is owed");
            shell.hardware = h;
            need(shell.AdviseSkipped(),card + ": given once it is read");
            alike(shell,walked[h],card + ", read after the first start");
            need(!shell.AdviseSkipped(),card + ", read after the first start: given once");
            shell = again(shell); shell.hardware = h;
            need(!shell.AdviseSkipped(),card + ": not given again at the next start");
            alike(shell,walked[h],card + ", at the next start");

            shell = first();
            skip(shell); shell = again(shell); shell.hardware = h;
            need(shell.page == "library" && shell.AdviseSkipped(),card + ": closed before the card was read, given at the next start"); add(shell);
            alike(shell,walked[h],card + ", read at the next start");

            shell = first();
            shell.hardware = h; add(shell); shell = again(shell);
            need(shell.page != "setup" && !shell.prefs.onboarded && shell.prefs.adviceOwed,card + ": the window closed on the page of the game");
            shell.hardware = h;
            need(shell.AdviseSkipped(),card + ": the window closed on the page of the game, given at the next start");
            alike(shell,walked[h],card + ", the window closed on the page of the game");
        }

        var six = pcs[0];
        var picks = new Dictionary<string,Action<Shell,GameEntry>> {
            {"the console of the game",(s,g) => s.ChooseConsole(g,"series-s")},
            {"the console of the next games",(s,g) => { s.prefs.console = "series-s"; s.Persist(); }},
            {"the streaming budget",(s,g) => { s.prefs.PickStream(4000); s.Persist(); }},
            {"the budget of the card",(s,g) => { s.prefs.cardBudget = 6144; s.Persist(); }},
            {"a setting of the game",(s,g) => { var x = s.GraphicsFor(g); x.DrawDistance = 90; s.SaveFor(g,x); }},
            {"the sound",(s,g) => { var x = s.GraphicsFor(g); x.SetAudio("volume",50); s.SaveFor(g,x); }},
            {"a preset",(s,g) => { var x = s.GraphicsFor(g); GraphicsPresets.Write(GraphicsPresets.Find(GraphicsPresets.Console),x,s.PcFor(x)); s.SaveFor(g,x); }},
            {"another preset",(s,g) => { var x = s.GraphicsFor(g); GraphicsPresets.Write(GraphicsPresets.Find(GraphicsPresets.Balanced),x,s.PcFor(x)); s.SaveFor(g,x); }},
            {"a setting, in the game",(s,g) => { var x = GraphicsSettings.Load(s.TitleFolder(g)); x.Upscaler = "fsr"; x.Save(s.TitleFolder(g),"overlay"); }},
            {"a setting of every game",(s,g) => { var x = GraphicsSettings.Load(s.home); x.TextureDetail = 1; x.Save(s.home,"launcher"); }},
        };
        foreach (var pick in picks) {
            var shell = first();
            var g = add(shell); skip(shell); shell.TitleHome(g);
            pick.Value(shell,g);
            string left = state(shell);
            shell.hardware = six;
            need(!shell.AdviseSkipped() && !shell.prefs.adviceOwed,pick.Key + " picked since: nothing given, nothing owed");
            same(state(shell),left.Replace("owed True","owed False"),pick.Key + " picked since");
            shell = again(shell); shell.hardware = six;
            need(!shell.AdviseSkipped(),pick.Key + " picked since: nothing at the next start either");
        }

        var look = first();
        add(look); look.Step(SetupIndex("look")); look.ChooseFirstPreset(GraphicsPresets.Quality); skip(look);
        look.hardware = six;
        need(look.NothingPicked,"a preset picked on its page is no other pick: " + picked(look));
        need(look.AdviseSkipped() && look.prefs.firstPreset == GraphicsPresets.Quality && look.prefs.console == "series-s","a preset picked on its page, the card read later: the rest is given");
        foreach (string where in look.AllSettingsHomes()) {
            var g = GraphicsSettings.Load(where); var now = GraphicsPresets.State(g,GraphicsPresets.BuiltIn,look.PcFor(g));
            need(now.Recorded && now.Preset.Id == GraphicsPresets.Quality && now.Rows.Count == 0 && g.HasRecommended(look.Tuned),"the preset picked on its page stays, made for the card once it is read");
        }
        look = first();
        add(look); look.Step(SetupIndex("look")); look.ChooseFirstPreset(GraphicsPresets.Quality); skip(look);
        var changed = GraphicsSettings.Load(look.home); changed.DrawDistance = 60; changed.Save(look.home,"launcher");
        look.hardware = six;
        need(!look.AdviseSkipped() && look.prefs.console == "series-x" && GraphicsSettings.Load(look.home).DrawDistance == 60,"a preset picked on its page, then a setting: nothing given");

        Action<Shell,string,string> looks = (shell,want,what) => {
            foreach (string where in shell.AllSettingsHomes()) need(PictureLook.Of(GraphicsSettings.Load(where)) == want,what + (where == shell.home ? ", every game" : ", the game"));
        };
        look = first();
        add(look); look.Step(SetupIndex("look")); skip(look);
        need(look.prefs.firstLook == null,"the image look passed over: nothing recorded");
        looks(look,PictureLook.Console,"the image look passed over: as on console");
        look = first();
        look.Step(SetupIndex("look")); look.ChooseFirstPreset(GraphicsPresets.Quality); look.ChooseFirstLook(PictureLook.Pc); skip(look);
        look.hardware = six;
        need(look.NothingPicked && look.AdviseSkipped(),"PC look picked on its page is no other pick, the rest is given: " + picked(look));
        add(look); looks(look,PictureLook.Pc,"PC look, the card read and the game added later");
        look = first();
        var ownGame = add(look); var ownPick = look.GraphicsFor(ownGame); GameMenu.Choose(ownPick,PictureLook.Blur,"on"); look.SaveFor(ownGame,ownPick);
        look.Step(SetupIndex("look")); look.ChooseFirstLook(PictureLook.Pc);
        ownPick = GraphicsSettings.Load(look.TitleFolder(ownGame));
        need(GameMenu.Chosen(ownPick,PictureLook.Blur) == "on" && !ScreenEffects.Kept(ownPick,PictureLook.Corners),"PC look keeps the motion blur the player turned on");
        look = first();
        ownGame = add(look); ownGame.lastPlayed = DateTime.UtcNow.Ticks; look.Persist();
        look.Step(SetupIndex("look")); look.ChooseFirstLook(PictureLook.Pc);
        need(PictureLook.Of(GraphicsSettings.Load(look.TitleFolder(ownGame))) == PictureLook.Console && PictureLook.Of(GraphicsSettings.Load(look.home)) == PictureLook.Pc,"PC look leaves a game already played alone");

        var played = first();
        var game = add(played); skip(played); played.TitleHome(game);
        game.lastPlayed = DateTime.UtcNow.Ticks; played.Persist();
        string before = state(played);
        played.hardware = six;
        need(played.AdviseSkipped() && game.console == "series-x" && played.prefs.console == "series-s" && GraphicsSettings.Load(played.home).TextureDetail == 0,"a game played meanwhile: the next ones get Ultra");
        need(state(played).Split('\n').Last(x => x.StartsWith("the game: ",StringComparison.Ordinal)) == before.Split('\n').Last(x => x.StartsWith("the game: ",StringComparison.Ordinal)),
            "a game played meanwhile: its own settings stay");

        foreach (bool left in new[]{ true, false }) foreach (var h in pcs) {
            string home = folder(), who = h.Preferred.name + (left ? ", an earlier version, its first start left" : ", an earlier version, its window closed during the first start");
            var p = own(home); p.onboarded = left;
            p.library.Add(new GameEntry { path = Path.Combine(root,"game","title.exe"), lastPlayed = left ? DateTime.UtcNow.Ticks : 0 }); p.Write(home);
            string file = Path.Combine(home,"settings");
            var json = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(file)); json.Remove("adviceOwed"); File.WriteAllText(file,Files.Json.Serialize(json));
            GraphicsSettings.Ensure(home,"en");
            var shell = open(home,Preferences.Load(home));
            shell.TitleHome(shell.prefs.library[0]);
            string was = state(shell);
            need(shell.page != "setup" && !shell.prefs.adviceOwed,who + ": nothing owed");
            shell.hardware = h;
            need(!shell.AdviseSkipped(),who + ": nothing given");
            shell.OpenSetup(); shell.Go("library");
            shell.OpenSetup(); shell.Step(SetupIndex("game")); shell.Step(SetupIndex("pc")); shell.Go("library");
            need(!shell.AdviseSkipped() && saved(shell).onboarded,who + ", the first start seen again: nothing given");
            same(state(shell),was,who);
        }

        try {
            Environment.SetEnvironmentVariable(SkippedAdvice,"0");
            var off = first();
            off.hardware = six; add(off); string was = state(off); skip(off);
            need(!off.AdviseSkipped() && off.prefs.console == "series-x" && off.prefs.streamBudget == 0,SkippedAdvice + "=0: nothing given");
            same(state(off),was,SkippedAdvice + "=0");
            off.OpenSetup(); off.Step(SetupIndex("pc")); off.Go("library");
            same(state(off),was,SkippedAdvice + "=0, the first start seen again");
            off = first();
            off.hardware = six; add(off); off.Step(SetupIndex("pc")); skip(off);
            alike(off,walked[six],SkippedAdvice + "=0, its page seen");
        } finally { Environment.SetEnvironmentVariable(SkippedAdvice,null); }
        Console.WriteLine("skippedStart: " + pcs.Length + " cards get what their page writes when it is skipped, at once or when the card is read, once; " + picks.Count
            + " kinds of picks keep it away; an installed player is never changed");
    }
}
}
