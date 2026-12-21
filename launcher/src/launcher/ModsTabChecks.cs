// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;

namespace Coroq {
internal sealed partial class Shell {
    static void NeedModsTab(bool ok,string what) { if (!ok) throw new InvalidOperationException("modsTab: " + what); }

    internal static void ModsTabChecks(string home) {
        UiContext();
        bool still = Motion.Still;
        Motion.Still = true;
        try {
            NeedModsTab(GameTabs.SequenceEqual(new[]{"overview","settings","performance","saves","mods"}),"the game's tabs: Overview, Game settings, Performance, Saves, Mods");
            var pages = new[]{Key.D1,Key.D2,Key.D3,Key.D4}.Select(k => ShortcutOf(k,ModifierKeys.Control,false)).ToList();
            NeedModsTab(pages.SequenceEqual(new[]{"page:library","page:news","page:help","page:settings"}),"Ctrl 1 to 4: the rail's pages in order (" + String.Join(",",pages) + ")");
            NeedModsTab(ReopenTarget("details",null,"mods",1) == "mods:1" && ReopenTarget("details",null,"mods",-1) == "library" && ReopenTarget("mods",null) == "library",
                "reopen: the Mods tab of one game, never a Mods page");
            foreach (string code in Locale.Codes) {
                var l = new Locale(code,code);
                NeedModsTab(l.Strings.ContainsKey("gameTabMods") && l.T("gameTabMods").Trim().Length > 0 && l.T("gameTabMods").Length <= 16,code + ": the tab's name");
                NeedModsTab(l.T("keyPages").Contains(l.T("news")) && !l.T("keyPages").Contains(l.T("gameTabMods")),code + ": Ctrl 1 to 4 named as the rail (" + l.T("keyPages") + ")");
                NeedModsTab(l.T("modsFollowsCommon") != l.T("modsOwnOnly") && l.T("modsFollowsCommon").Contains(l.T("modsOwnList")),code + ": the common list's line names the switch");
                foreach (string gone in new[]{"navMods","modsPageTitle","modsScope","modsAllGames","modsFollows","modsCommonHint"})
                    NeedModsTab(!l.Strings.ContainsKey(gone),code + ": " + gone + " left");
            }
            string docs = GuideFolder();
            NeedModsTab(docs != null,"the docs folder");
            foreach (string topic in new[]{"mods","script-hooks"}) foreach (string suffix in new[]{".md",".fr.md"}) {
                string text = File.ReadAllText(Path.Combine(docs,topic + suffix));
                foreach (string old in new[]{"left column","Mods page","colonne de gauche","page Mods","Ctrl+3"})
                    NeedModsTab(text.IndexOf(old,StringComparison.Ordinal) < 0,topic + suffix + " still says " + old);
                NeedModsTab(text.Contains(suffix == ".md" ? "**Mods** tab" : "onglet **Mods**"),topic + suffix + ": the game's Mods tab");
            }
            foreach (string lang in new[]{"en","fr"}) {
                var shell = new Shell(home,new Preferences { onboarded = true, language = lang },true);
                try { shell.CheckModsTab(lang); }
                finally { shell.Close(); }
            }
        } finally { Motion.Still = still; }
        Console.WriteLine("modsTab: no Mods in the rail nor at Ctrl 3; Mods is the game's last tab, the game's own list or the common one edited there, "
            + "drops and reopenings land on it, Play once without mods kept outside it; 9 languages, both guides");
    }

    void CheckModsTab(string lang) {
        view = new Size(1280,800);
        page = "library"; Draw();
        NeedModsTab(!navigation.ContainsKey("mods") && new[]{"library","news","help","settings"}.All(navigation.ContainsKey) && !navigation.ContainsKey("warmup"),lang + ": the rail without Mods");
        NeedModsTab(navigation.Values.All(n => NameOf(n) != T("gameTabMods")),lang + ": no rail entry named Mods");
        var game = prefs.library[1];
        game.ownMods = false; game.mods = null; game.scriptHooks = null;
        detailsTab = "performance"; Go("details",game);
        NeedModsTab(DropKind == "games" && ModsGame == null,lang + ": Performance takes a dropped game, not mods");
        NeedModsTab(LogicalTexts(stage).Contains(T("modsOnce")) && LogicalAll<Button>(stage).Any(b => NameOf(b) == T("playWithoutMods")),lang + ": Play once without mods kept outside the Mods tab");
        var tabs = LogicalAll<RadioButton>(detailsSwitch).ToList();
        NeedModsTab(tabs.Select(t => t.Content as string).SequenceEqual(new[]{T("gameOverview"),T("gameSettings"),T("gameTabPerformance"),T("gameTabSaves"),T("gameTabMods")}),
            lang + ": the tabs' names in order");
        tabs[4].IsChecked = true;
        NeedModsTab(page == "details" && detailsTab == "mods" && current == game && OnModsTab && ModsGame == game && DropKind == "mods",lang + ": the Mods tab opens on the game");
        NeedModsTab(navigation[GameKey(game)].IsChecked == true,lang + ": the rail keeps the game selected");
        var said = LogicalTexts(stage).ToList();
        NeedModsTab(said.Contains(T("modsTitle")) && said.Contains(T("scriptHooks")) && said.Contains(T("modsWarning")) && said.Contains(T("modsFollowsCommon")),lang + ": the mods' cards and the common list's line");
        NeedModsTab(LogicalAll<Button>(stage).Any(b => NameOf(b) == T("modsGuide")) && LogicalAll<Button>(stage).Any(b => NameOf(b) == T("playWithoutMods")),lang + ": the guide and Play once without mods");
        NeedModsTab(!LogicalAll<ComboBox>(stage).Any(),lang + ": no list picker: the tab is the game's");
        Func<string,CheckBox> toggle = name => LogicalAll<CheckBox>(stage).Single(c => NameOf(c) == name);
        Action<CheckBox> click = box => { box.IsChecked = box.IsChecked != true; box.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent)); };
        var common = new List<string>(prefs.mods);
        NeedModsTab(common.Contains("free-camera.dll"),lang + ": the sample's common list");
        click(toggle("free-camera.dll"));
        NeedModsTab(!prefs.mods.Contains("free-camera.dll") && game.mods == null && detailsTab == "mods",lang + ": a game on the common list changes the common list");
        click(toggle("free-camera.dll"));
        NeedModsTab(prefs.mods.Contains("free-camera.dll") && game.mods == null,lang + ": turned back on in the common list");
        common = new List<string>(prefs.mods);
        click(toggle(T("modsOwnList")));
        NeedModsTab(game.ownMods && game.mods != null && game.mods.SequenceEqual(common) && detailsTab == "mods" && LogicalTexts(stage).Contains(T("modsOwnOnly")),
            lang + ": its own list starts from the common one");
        click(toggle("free-camera.dll"));
        NeedModsTab(!game.mods.Contains("free-camera.dll") && prefs.mods.SequenceEqual(common),lang + ": its own list changes alone");
        var other = prefs.library[0];
        detailsTab = "mods"; Go("details",other);
        NeedModsTab(current == other && toggle(T("modsOwnList")).IsChecked == false && toggle("free-camera.dll").IsChecked == true,lang + ": another game keeps the common list");
        page = "library"; detailsTab = "overview"; current = null;
        ReopenOn("mods:1");
        NeedModsTab(page == "details" && detailsTab == "mods" && current == prefs.library[1],lang + ": mods:1 reopens on that game's Mods tab");
        page = "news"; detailsTab = "overview";
        ReopenOn("mods");
        NeedModsTab(page == "details" && detailsTab == "mods" && current == (Library.Recent(prefs.library) ?? prefs.library[0]),lang + ": mods reopens on the last game's Mods tab");
        NeedModsTab(ReopenWhere() == "mods:" + prefs.library.IndexOf(current),lang + ": the Mods tab said as mods:<game>");
        Go("news");
        NeedModsTab(DropKind == "games" && ModsGame == null && ReopenWhere() == "news",lang + ": off the tab, drops add games");
        CloseTour(false);
    }
}
}
