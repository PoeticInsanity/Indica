// Copyright (C) 2026 the Coroq contributors and Indica contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;

namespace Coroq {
// Targeted synthetic checks for moving Achievements into the
// supported game's details tab strip (immediately after Mods). Disposable temp
// fixtures only; no live game, profile, launcher UI, network or production data.
internal sealed partial class Shell {
    static void NeedDetails(bool ok,string what) { if (!ok) throw new InvalidOperationException("achievementsDetails: " + what); }

    static GameEntry DetailGame(string root,string folder,string title,string titleId,string exeName) {
        string content = Directory.CreateDirectory(Path.Combine(root,folder)).FullName;
        string manifest = "<Game><Identity Name='Synthetic.Game'/>" +
            (String.IsNullOrEmpty(titleId) ? "" : "<TitleId>" + titleId + "</TitleId>") +
            "<ExecutableList><Executable Name='" + exeName + "' TargetDeviceFamily='Scarlett'/></ExecutableList>" +
            "<ShellVisuals DefaultDisplayName='" + title.Replace("'","''") + "'/></Game>";
        File.WriteAllText(Path.Combine(content,GameFolder.Manifest),manifest);
        string exe = Path.Combine(content,exeName);
        File.WriteAllText(exe,"synthetic");
        return new GameEntry { title = title, path = exe, added = 1, lastPlayed = 1, shaders = "ready", console = "series-x" };
    }

    static Preferences DetailPrefs(string root,string language = "en") {
        var prefs = new Preferences { onboarded = true, language = language, data = Path.Combine(root,"data"), cache = Path.Combine(root,"cache") };
        string a = Directory.CreateDirectory(Path.Combine(root,"profiles","aaaaaaaaaaaa")).FullName;
        string b = Directory.CreateDirectory(Path.Combine(root,"profiles","bbbbbbbbbbbb")).FullName;
        prefs.profiles = new List<PlayerProfile> {
            new PlayerProfile { id = "aaaaaaaaaaaa", name = "Profile A", kind = PlayerProfiles.Player, folder = a, created = 1 },
            new PlayerProfile { id = "bbbbbbbbbbbb", name = "Profile B", kind = PlayerProfiles.Player, folder = b, created = 2 }
        };
        prefs.profile = "aaaaaaaaaaaa";
        return prefs;
    }

    static void SeedDetailProgress(string home,Preferences prefs,AchievementCatalog catalog) {
        var at = new DateTime(2026,12,27,20,1,0,DateTimeKind.Utc);
        prefs.profile = "aaaaaaaaaaaa";
        AchievementApplyResult a = AchievementsStore.ApplyEvents(home,prefs,catalog,new[] {
            new AchievementEvent { TitleId = AchievementsModel.TitleId, AchievementId = 1, Percent = 25, ObservedAtUtc = "2026-12-27T20:00:00Z", Source = AchievementsModel.SourceEngineLocal }
        },at);
        NeedDetails(a.Persisted && a.Accepted == 1,"profile A synthetic partial progress persisted");
        prefs.profile = "bbbbbbbbbbbb";
        AchievementApplyResult b = AchievementsStore.ApplyEvents(home,prefs,catalog,new[] {
            new AchievementEvent { TitleId = AchievementsModel.TitleId, AchievementId = 1, Percent = 100, ObservedAtUtc = "2026-12-27T20:02:00Z", Source = AchievementsModel.SourceEngineLocal }
        },at.AddMinutes(1));
        NeedDetails(b.Persisted && b.Accepted == 1 && b.Snapshot.Entries[1].UnlockedAtUtc == null,"profile B synthetic first-observation completion persisted with unknown date");
        prefs.profile = "aaaaaaaaaaaa";
    }

    static Shell DetailShell(string home,Preferences prefs,params GameEntry[] games) {
        var shell = new Shell(home,prefs,true);
        shell.prefs.library = new List<GameEntry>(games);
        shell.Draw();
        shell.Lay();
        return shell;
    }

    static List<RadioButton> DetailTabs(Shell shell) { return Options(shell.detailsSwitch); }

    internal static void AchievementsDetailsChecks(string root,string home) {
        UiContext();
        bool still = Motion.Still;
        Motion.Still = true;
        string gateVar = AchievementsUiHost.GateVariable;
        string savedGate = Environment.GetEnvironmentVariable(gateVar);
        string savedStorage = Environment.GetEnvironmentVariable("COROQ_LAUNCHER_STORAGE");
        string savedHeadless = Environment.GetEnvironmentVariable("COROQ_TEST_HEADLESS");
        Func<IAchievementsUiCatalog> savedCatalog = AchievementsUiHost.CatalogProvider;
        Func<IAchievementsUiSnapshot> savedSnapshot = AchievementsUiHost.SnapshotProvider;
        string dir = Path.Combine(root,"achievements-details");
        Directory.CreateDirectory(dir);
        try {
            Environment.SetEnvironmentVariable("COROQ_LAUNCHER_STORAGE","1");
            Environment.SetEnvironmentVariable("COROQ_TEST_HEADLESS","1");
            Environment.SetEnvironmentVariable(gateVar,"1");
            GameEntry supported = DetailGame(dir,"GTAVI","Grand Theft Auto VI","7952987A","GTAVI.exe");
            GameEntry supportedLower = DetailGame(dir,"GTAVI-lower","Grand Theft Auto VI copy","7952987a","GTAVI.exe");
            GameEntry unsupported = DetailGame(dir,"Other","Synthetic Other Game","4F1A22C0","other.exe");
            GameEntry noManifest = new GameEntry { title = "No Manifest", path = Path.Combine(dir,"loose","other.exe"), shaders = "ready", console = "series-x" };

            // 1. Supported game identity fails closed; only GTA VI gets the tab, immediately after Mods.
            NeedDetails(!AchievementsIntegration.SupportedGame(null) && !AchievementsIntegration.SupportedGame(noManifest)
                && !AchievementsIntegration.SupportedGame(unsupported),"null/missing/other-title identities are unsupported");
            NeedDetails(AchievementsIntegration.SupportedGame(supported) && AchievementsIntegration.SupportedGame(supportedLower),"GTA VI title id identity is supported (case-insensitive)");
            var idPrefs = DetailPrefs(dir,"en");
            NeedDetails(!AchievementsUiHost.EnabledForGame(idPrefs,unsupported) && !AchievementsUiHost.EnabledForGame(idPrefs,noManifest),"unsupported games never enable the achievements tab");
            NeedDetails(AchievementsUiHost.EnabledForGame(idPrefs,supported) == AchievementsUiHost.GateOn,"supported game follows the build/env gate");
            Environment.SetEnvironmentVariable(gateVar,"0");
            NeedDetails(!AchievementsUiHost.EnabledForGame(idPrefs,supported),"explicit env opt-out hides the tab even for GTA VI");
            Environment.SetEnvironmentVariable(gateVar,null);
            var opted = new Preferences { achievementsOff = true };
            NeedDetails(!AchievementsUiHost.EnabledForGame(opted,supported),"persisted user opt-out hides the tab even for GTA VI");
            Environment.SetEnvironmentVariable(gateVar,"1");
            NeedDetails(TabsForGame(supported,idPrefs).SequenceEqual(new[]{"overview","settings","performance","saves","mods","achievements"}),"supported game tabs put Achievements immediately after Mods");
            NeedDetails(TabsForGame(unsupported,idPrefs).SequenceEqual(GameTabs) && TabsForGame(noManifest,idPrefs).SequenceEqual(GameTabs),"unsupported game keeps the five existing tabs");
            NeedDetails(ReopenTarget("achievements",null) == "library" && ReopenTarget("details",null,"achievements",2,true,true) == "achievements:2"
                && ReopenTarget("details",null,"achievements",2,true,false) == "library" && ReopenTarget("details",null,"achievements",-1,true,true) == "library"
                && ReopenTarget("details",null,"achievements",2,false,true) == "library","static reopen maps only supported gated game-details achievements routes");
            NeedDetails(ReopenTarget("mods",null) == "library" && ReopenTarget("details",null,"mods",1) == "mods:1","existing Mods routes unchanged");

            // 2. Details integration: tabs, game header/Play, active styling, localized view, fallback.
            using (var fx = new DetailFixture(dir,home,new[]{ unsupported, supported })) {
                Shell shell = fx.Shell;
                var tabs = DetailTabs(shell);
                NeedDetails(tabs.Count == 6 && tabs.Select(t => t.Content as string).SequenceEqual(new[]{
                    shell.T("gameOverview"),shell.T("gameSettings"),shell.T("gameTabPerformance"),shell.T("gameTabSaves"),shell.T("gameTabMods"),shell.T("achTitle") }),
                    "supported details strip shows six localized tabs in order with Achievements after Mods");
                NeedDetails(shell.detailsHead != null && shell.detailsHead.Whole.IsDescendantOf(shell.stage.Child) && shell.detailsHead.Play != null
                    && shell.detailsHead.Play.IsDescendantOf(shell.detailsHead.Whole),"game header and Play remain in the details page");
                shell.OpenTab(supported,"achievements"); shell.Lay();
                NeedDetails(shell.detailsTab == "achievements" && shell.detailsHead.Whole.IsDescendantOf(shell.stage.Child) && shell.detailsHead.Play.IsDescendantOf(shell.detailsHead.Whole),
                    "achievements tab opens inside details with game header and Play retained");
                tabs = DetailTabs(shell);
                NeedDetails(tabs.Count == 6 && tabs[5].IsChecked == true && tabs.Take(5).All(t => t.IsChecked == false),"Achievements is the sixth active tab");
                var mark = Marks.Part(tabs[5],"Mark");
                NeedDetails(mark != null && mark.Visibility == Visibility.Visible,"active Achievements tab keeps the shared active tab mark styling");
                NeedDetails(shell.achievementsModel != null && shell.achievementsModel.Total == 54 && shell.achievementsModel.Completed == 0
                    && shell.achievementsModel.Items.First(i => i.Id == 1).Percent == 25,"achievements view is scoped to the active profile's stored progress");
                var said = LogicalTexts(shell.stage).ToList();
                NeedDetails(said.Contains(shell.T("achLocalNote")) && said.Contains(shell.T("achSummary",0,54)),"localized achievements view renders inside the game details tab");
                NeedDetails(shell.tourTargets.ContainsKey("play") && ReferenceEquals(shell.detailsHead.Play,shell.tourTargets["play"])
                    && shell.detailsHead.Play.Visibility == Visibility.Visible && shell.detailsHead.Play.ActualWidth > 0,"Play control remains visible in the compact game header");
                NeedDetails(!shell.navigation.ContainsKey("achievements") && shell.navigation.Values.All(n => NameOf(n) != shell.T("achTitle")),"no standalone Achievements footer nav item exists");

                shell.OpenTab(supported,"mods"); shell.Lay();
                NeedDetails(shell.detailsTab == "mods" && shell.achievementsModel == null && !LogicalTexts(shell.stage).Contains(shell.T("achLocalNote")),"leaving Achievements clears its cached model/view");
                shell.OpenTab(supported,"achievements"); shell.Lay();
                NeedDetails(shell.detailsTab == "achievements" && shell.achievementsModel != null && DetailTabs(shell)[5].IsChecked == true,"re-entering Achievements rebuilds the tab");
                shell.Go("details",unsupported); shell.Lay();
                NeedDetails(shell.current == unsupported && shell.detailsTab == "overview" && shell.achievementsModel == null && DetailTabs(shell).Count == 5
                    && !DetailTabs(shell).Any(t => t.Content as string == shell.T("achTitle")),"switching to an unsupported game leaves Achievements and shows five tabs");
                NeedDetails(!LogicalTexts(shell.stage).Contains(shell.T("achLocalNote")) && !LogicalTexts(shell.stage).Contains(shell.T("achSummary",0,54)),
                    "unsupported game shows no stale achievements content");
                shell.OpenTab(unsupported,"achievements"); shell.Lay();
                NeedDetails(shell.detailsTab == "overview" && DetailTabs(shell).Count == 5,"OpenTab achievements is refused on an unsupported game");
                shell.Go("details",supported); shell.Lay();
                NeedDetails(shell.detailsTab == "overview" && DetailTabs(shell).Count == 6,"returning to the supported game restores six tabs on overview");
            }

            // 3. Gate/opt-out and provider failure behavior in details.
            Environment.SetEnvironmentVariable(gateVar,"0");
            using (var fx = new DetailFixture(dir,home,new[]{ supported, unsupported })) {
                NeedDetails(fx.Shell.detailsTab == "overview" && DetailTabs(fx.Shell).Count == 5
                    && !DetailTabs(fx.Shell).Any(t => t.Content as string == fx.Shell.T("achTitle")),"env opt-out hides the details Achievements tab");
                fx.Shell.OpenTab(supported,"achievements"); fx.Shell.Lay();
                NeedDetails(fx.Shell.detailsTab == "overview" && fx.Shell.achievementsModel == null,"env opt-out refuses opening the Achievements tab");
            }
            Environment.SetEnvironmentVariable(gateVar,null);
            using (var fx = new DetailFixture(dir,home,new[]{ supported })) {
                fx.Prefs.achievementsOff = true;
                fx.Shell.Draw(); fx.Shell.Go("details",supported); fx.Shell.Lay();
                NeedDetails(fx.Shell.detailsTab == "overview" && DetailTabs(fx.Shell).Count == 5,"persisted opt-out hides the details Achievements tab");
            }
            Environment.SetEnvironmentVariable(gateVar,"1");
            using (var fx = new DetailFixture(dir,home,new[]{ supported })) {
                Func<IAchievementsUiSnapshot> original = AchievementsUiHost.SnapshotProvider;
                try {
                    AchievementsUiHost.SnapshotProvider = delegate { throw new InvalidOperationException("synthetic details provider failure"); };
                    fx.Shell.lastPageFailure = null;
                    fx.Shell.OpenTab(supported,"achievements");
                    NeedDetails(fx.Shell.detailsTab == "achievements" && fx.Shell.lastPageFailure != null
                        && fx.Shell.lastPageFailure.Message == "synthetic details provider failure","provider errors are caught inside the details tab");
                } finally { AchievementsUiHost.SnapshotProvider = original; }
                fx.Shell.lastPageFailure = null;
                fx.Shell.OpenTab(supported,"achievements"); fx.Shell.Lay();
                NeedDetails(fx.Shell.lastPageFailure == null && fx.Shell.achievementsModel != null && fx.Shell.achievementsModel.Completed == 0,"details tab recovers after provider failure");
            }

            // 4. Profile switching isolates progress and refreshes the same tab without leakage.
            using (var fx = new DetailFixture(dir,home,new[]{ supported, unsupported })) {
                Shell shell = fx.Shell;
                shell.OpenTab(supported,"achievements"); shell.Lay();
                AchievementsUiModel before = shell.achievementsModel;
                NeedDetails(before.Completed == 0 && before.Items.First(i => i.Id == 1).Percent == 25,"profile A shown before switching");
                NeedDetails(AchievementsUiHost.ReadSnapshot().ProfileId == "aaaaaaaaaaaa","snapshot provider reports active profile A");
                fx.Prefs.profile = "bbbbbbbbbbbb";
                shell.RenderPage(false); shell.Lay();
                NeedDetails(shell.detailsTab == "achievements" && shell.achievementsModel != null && !Object.ReferenceEquals(before,shell.achievementsModel),
                    "profile switch rebuilds the achievements tab model");
                NeedDetails(shell.achievementsModel.Completed == 1 && shell.achievementsModel.Items.First(i => i.Id == 1).Percent == 100
                    && shell.achievementsModel.Items.First(i => i.Id == 1).DateKnown == false,"profile B data appears after switch and stays honestly unknown-dated");
                NeedDetails(LogicalTexts(shell.stage).Contains(shell.T("achSummary",1,54)) && !LogicalTexts(shell.stage).Contains(shell.T("achSummary",0,54)),
                    "profile A summary does not leak into profile B");
                NeedDetails(AchievementsUiHost.ReadSnapshot().ProfileId == "bbbbbbbbbbbb","snapshot provider follows active profile B");
                NeedDetails(AchievementsUiHost.ProfileScope(fx.Prefs) == "bbbbbbbbbbbb","profile scope keys per active profile");
                fx.Prefs.profile = "aaaaaaaaaaaa";
                shell.RenderPage(false); shell.Lay();
                NeedDetails(shell.achievementsModel.Completed == 0 && shell.achievementsModel.Items.First(i => i.Id == 1).Percent == 25
                    && LogicalTexts(shell.stage).Contains(shell.T("achSummary",0,54)) && !LogicalTexts(shell.stage).Contains(shell.T("achSummary",1,54)),
                    "switching back restores profile A without profile B leakage");
                fx.Prefs.profile = "bbbbbbbbbbbb";
                shell.Go("details",unsupported); shell.Lay();
                NeedDetails(shell.achievementsModel == null && !LogicalTexts(shell.stage).Contains(shell.T("achSummary",1,54)),
                    "leaving the supported game clears the active-profile achievements view");
            }

            // 5. Keyboard/gamepad navigation across the six tabs cycles and opens each tab.
            using (var fx = new DetailFixture(dir,home,new[]{ supported, unsupported })) {
                Shell shell = fx.Shell;
                shell.ShowInTaskbar = false; shell.WindowStartupLocation = WindowStartupLocation.Manual; shell.Left = 40; shell.Top = 40;
                shell.Show(); shell.Activate();
                PumpUntil(() => shell.IsActive && shell.layout != null && shell.layout.ActualWidth > 0,10000,"the details test window is active");
                try {
                    var tabs = DetailTabs(shell);
                    NeedDetails(tabs.All(t => t.Focusable && t.IsTabStop && t.Visibility == Visibility.Visible && t.ActualWidth > 0 && t.ActualHeight > 0),"all six tabs are visible tab stops");
                    tabs[4].Focus(); Settle();
                    PressKey(shell,Key.Right);
                    NeedDetails(shell.detailsTab == "achievements","keyboard Right from Mods opens Achievements");
                    var next = DetailTabs(shell);
                    NeedDetails(next.Count == 6 && next[5].IsChecked == true && next[5].IsKeyboardFocused,"keyboard focus stays on the newly active sixth tab");
                    PressKey(shell,Key.Right);
                    NeedDetails(shell.detailsTab == "overview" && DetailTabs(shell)[0].IsChecked == true && DetailTabs(shell)[0].IsKeyboardFocused,"keyboard Right wraps to Overview");
                    PressKey(shell,Key.Left);
                    NeedDetails(shell.detailsTab == "achievements" && DetailTabs(shell)[5].IsChecked == true && DetailTabs(shell)[5].IsKeyboardFocused,"keyboard Left wraps back to Achievements");
                    shell.Move(DetailTabs(shell)[5],FocusNavigationDirection.Left);
                    Settle();
                    NeedDetails(shell.detailsTab == "mods" && DetailTabs(shell)[4].IsChecked == true && DetailTabs(shell)[4].IsKeyboardFocused,"gamepad/focus Move Left reaches Mods and keeps focus");
                    shell.Move(DetailTabs(shell)[4],FocusNavigationDirection.Right);
                    Settle();
                    NeedDetails(shell.detailsTab == "achievements" && DetailTabs(shell)[5].IsChecked == true && DetailTabs(shell)[5].IsKeyboardFocused,"gamepad/focus Move Right opens Achievements and keeps focus");
                    shell.OpenTab(supported,"overview"); shell.Lay();
                    NeedDetails(shell.detailsTab == "overview" && DetailTabs(shell)[0].IsChecked == true,"OpenTab still selects the expected tab");
                } finally { shell.Close(); }
            }

            // 6. Legacy reopen routes: old "achievements" maps to the supported game's details tab,
            // while disabled/unsupported/out-of-range targets safely fall back to library.
            using (var fx = new DetailFixture(dir,home,new[]{ unsupported, supported })) {
                Shell shell = fx.Shell;
                shell.ReopenOn("achievements");
                NeedDetails(shell.page == "details" && shell.current == supported && shell.detailsTab == "achievements","legacy achievements route opens the supported game's Achievements tab");
                string route = shell.ReopenWhere();
                NeedDetails(route == "achievements:" + fx.Prefs.library.IndexOf(supported),"reopen route for active details achievements tab is game-scoped");
                shell.page = "library"; shell.current = null; shell.detailsTab = "overview";
                shell.ReopenOn(route);
                NeedDetails(shell.page == "details" && shell.detailsTab == "achievements" && shell.current == supported,"new achievements:<index> route round-trips to the same game tab");
                shell.page = "library"; shell.current = unsupported;
                shell.ReopenOn("achievements");
                NeedDetails(shell.page == "library","legacy achievements route with unsupported selected game falls back to library");
                shell.ReopenOn("achievements:0");
                NeedDetails(shell.page == "library","achievements route on unsupported game index falls back to library");
                shell.ReopenOn("achievements:1");
                NeedDetails(shell.page == "details" && shell.current == supported && shell.detailsTab == "achievements","achievements:<index> opens the indexed supported game");
                shell.page = "library"; shell.current = null; shell.detailsTab = "overview";
                shell.ReopenOn("achievements:99");
                NeedDetails(shell.page == "library","out-of-range achievements index falls back to library");
                shell.ReopenOn("achievements:not-a-number");
                NeedDetails(shell.page == "library","malformed achievements index falls back to library");
                Environment.SetEnvironmentVariable(gateVar,"0");
                shell.ReopenOn("achievements:1");
                NeedDetails(shell.page == "library","disabled gate legacy/new achievements route falls back to library");
                Environment.SetEnvironmentVariable(gateVar,"1");
            }

            // 7. Narrow widths and all nine translations: every tab stays whole, visible and inside the window.
            string[] languages = Locale.Codes;
            int checkedLayouts = 0;
            foreach (string lang in languages) {
                foreach (Size size in (lang == "en" || lang == "de" || lang == "ru"
                    ? new[]{ new Size(853,485), new Size(960,520), new Size(1280,800) }
                    : new[]{ new Size(853,485), new Size(1280,800) })) {
                    var layoutPrefs = DetailPrefs(Path.Combine(dir,"layout-" + Guid.NewGuid().ToString("N")),lang);
                    SeedDetailProgress(home,layoutPrefs,AchievementsCatalogProvider.Create());
                    AchievementsIntegration.Install(home,layoutPrefs);
                    var shell = new Shell(home,layoutPrefs,true);
                    try {
                        shell.prefs.library = new List<GameEntry> { supported, unsupported };
                        shell.prefs.mods = new List<string>(); shell.prefs.scriptHooks = new List<string>();
                        shell.view = size;
                        shell.Draw(); shell.Go("details",supported); Settle(); shell.OpenTab(supported,"achievements"); Settle(); shell.Lay();
                        string at = lang + " " + size.Width + "x" + size.Height;
                        NeedDetails(shell.detailsTab == "achievements" && shell.achievementsModel != null,at + ": achievements tab renders");
                        var tabs = DetailTabs(shell);
                        NeedDetails(tabs.Count == 6 && tabs[5].IsChecked == true,at + ": all six tabs present with Achievements active");
                        foreach (var tab in tabs) {
                            Rect box = tab.TransformToAncestor(shell.root).TransformBounds(new Rect(tab.RenderSize));
                            NeedDetails(tab.Visibility == Visibility.Visible && tab.ActualWidth > 0 && tab.ActualHeight > 0,at + ": tab '" + tab.Content + "' is visible and measured");
                            NeedDetails(box.Left >= -0.5 && box.Right <= shell.root.ActualWidth + 0.5 && box.Top >= -0.5 && box.Bottom <= shell.root.ActualHeight + 0.5,
                                at + ": tab '" + tab.Content + "' stays inside the window (" + box + ")");
                            NeedDetails(tab.ActualWidth + tab.Margin.Left + tab.Margin.Right + 0.5 >= tab.DesiredSize.Width,at + ": tab '" + tab.Content + "' is not narrower than its text");
                        }
                        var faults = PageFaults(shell,at + " details achievements");
                        NeedDetails(faults.Count == 0,at + ": page faults: " + String.Join(" | ",faults.Take(6)));
                        NeedDetails(shell.detailsHead != null && shell.detailsHead.Play.Visibility == Visibility.Visible && shell.detailsHead.Play.ActualWidth > 0,at + ": Play remains visible");
                        checkedLayouts++;
                    } finally { shell.Close(); }
                }
            }
            NeedDetails(checkedLayouts == 9 * 2 + 3,"all locale/narrow layout combinations checked (" + checkedLayouts + ")");

            // 8. Synthetic long translations wrap within a narrow width without clipping any tab.
            using (var fx = new DetailFixture(dir,home,new[]{ supported })) {
                Shell shell = fx.Shell;
                try {
                    string[] longLabels = {
                        "Overview of the selected game", "Game settings and graphics options", "Performance measurements and records",
                        "Saves, copies and restore points", "Modifications and script hooks", "Achievements and unlock notices"
                    };
                    int changes = 0;
                    FrameworkElement strip = shell.Tabs("synthetic tabs",longLabels,0,delegate(int i) { changes += i + 1; },null,null);
                    var host = new Grid { Width = 360, Resources = shell.Resources };
                    host.Children.Add(strip);
                    host.Measure(new Size(360,Double.PositiveInfinity));
                    host.Arrange(new Rect(0,0,360,host.DesiredSize.Height));
                    host.UpdateLayout();
                    var wrapped = Below<RadioButton>(host).ToList();
                    NeedDetails(wrapped.Count == 6 && wrapped.All(t => t.ActualWidth > 0 && t.ActualHeight > 0),"long synthetic labels all materialize");
                    var tops = wrapped.Select(t => Math.Round(t.TransformToAncestor(host).Transform(new Point()).Y)).Distinct().ToList();
                    NeedDetails(tops.Count >= 2,"long synthetic labels wrap onto multiple tab rows at narrow width");
                    foreach (var tab in wrapped) {
                        Rect box = tab.TransformToAncestor(host).TransformBounds(new Rect(tab.RenderSize));
                        NeedDetails(box.Left >= -0.5 && box.Right <= 360.5,"wrapped tab '" + tab.Content + "' stays within narrow width (" + box + ")");
                        NeedDetails(tab.ActualWidth + tab.Margin.Left + tab.Margin.Right + 0.5 >= tab.DesiredSize.Width,"wrapped tab '" + tab.Content + "' keeps its whole label width");
                    }
                } finally { shell.Close(); }
            }

            Console.WriteLine("achievementsDetails: supported GTA VI identity only; Achievements sixth tab after Mods inside game details; standalone footer nav/page removed; game header/Play and active tab mark retained; localized view; profile/game switch isolation; keyboard cycling; legacy achievements:index and old achievements routes safe; disabled/opt-out/unsupported fallback; all 9 languages at 853x485/960x520/1280x800 with no clipped tabs/faults; long synthetic labels wrap; synthetic temp only: PASS");
        } finally {
            Environment.SetEnvironmentVariable(gateVar,savedGate);
            Environment.SetEnvironmentVariable("COROQ_LAUNCHER_STORAGE",savedStorage);
            Environment.SetEnvironmentVariable("COROQ_TEST_HEADLESS",savedHeadless);
            AchievementsUiHost.CatalogProvider = savedCatalog;
            AchievementsUiHost.SnapshotProvider = savedSnapshot;
            Motion.Still = still;
        }
    }

    sealed class DetailFixture : IDisposable {
        internal readonly Preferences Prefs;
        internal readonly Shell Shell;
        internal DetailFixture(string root,string home,GameEntry[] games) {
            string fixture = Path.Combine(root,"fixture-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(fixture);
            Prefs = DetailPrefs(fixture,"en");
            SeedDetailProgress(home,Prefs,AchievementsCatalogProvider.Create());
            AchievementsIntegration.Install(home,Prefs);
            Shell = new Shell(home,Prefs,true);
            Shell.prefs.library = new List<GameEntry>(games);
            Shell.prefs.mods = new List<string>(); Shell.prefs.scriptHooks = new List<string>();
            Shell.Draw();
            Shell.Go("details",games.First(g => AchievementsIntegration.SupportedGame(g)));
            Settle();
            Shell.Lay();
        }
        public void Dispose() { try { Shell.Close(); } catch (Exception) {} }
    }
}
}
