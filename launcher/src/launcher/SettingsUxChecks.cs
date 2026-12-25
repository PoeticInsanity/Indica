// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Documents;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    static readonly string[] SettingsNames = { "general","pc","controls","safety","storage","updates","privacy","agents","about" };
    static List<string> BrokenWords(FrameworkElement view) {
        return Below<TextBlock>(view).Where(t => t.ActualWidth > 0 && (t.IsVisible || VisibleInLayout(t)))
            .SelectMany(t => WordFit.Cut(t,t.ActualWidth).Select(w => "\u00AB" + w.Key + "\u00BB cut in two (" + Math.Round(w.Value) + " px in " + Math.Round(t.ActualWidth) + ")").Concat(BrokenLines(t))).ToList();
    }
    static IEnumerable<string> BrokenLines(TextBlock t) {
        if (t.TextWrapping != TextWrapping.Wrap) yield break;
        Func<char,bool> letter = c => Char.IsLetter(c) && c < 0x2E80;
        int moved;
        for (var at = t.ContentStart.GetLineStartPosition(1,out moved); at != null && moved == 1; at = at.GetLineStartPosition(1,out moved)) {
            string before = at.GetTextInRun(LogicalDirection.Backward), after = at.GetTextInRun(LogicalDirection.Forward);
            if (before.Length > 0 && after.Length > 0 && letter(before[before.Length - 1]) && letter(after[0]))
                yield return "\u00AB" + before.Substring(before.LastIndexOf(' ') + 1) + "|" + after.Split(' ')[0] + "\u00BB over two lines (" + Math.Round(t.ActualWidth,1) + " px)";
        }
    }
    void LayPage(Size size) {
        view = size; Draw();
        for (int pass = 0; pass < 2; pass++) { root.Measure(view); root.Arrange(new Rect(view)); root.UpdateLayout(); }
    }
    static void NeedFit(FrameworkElement part,string where,Action<bool,string> need) {
        var bad = Overflows(part).Concat(BrokenWords(part)).Distinct().ToList();
        need(bad.Count == 0,where + ": " + String.Join(" | ",bad.Take(5)));
    }

    static readonly Regex FullStop = new Regex(@"[.?!\u2026:\u3002\uFF1F\uFF01\uFF1A][\u00BB\u201D"")\uFF09]?$"), Shortened = new Regex(@"^\p{L}+\.$|\p{Nd}[\s\u00A0]\p{L}{1,4}\.$");
    static bool WellStopped(string text) {
        return text.Split('\n').Select(line => line.Trim()).Where(line => line.Length > 0).All(line => Several.IsMatch(line) ? FullStop.IsMatch(line)
            : !line.EndsWith(".",StringComparison.Ordinal) && !line.EndsWith("\u3002",StringComparison.Ordinal) || Shortened.IsMatch(line));
    }
    static void NeedStops(FrameworkElement part,string where,Action<bool,string> need) {
        var bad = LogicalTexts(part).Where(t => !WellStopped(t)).Distinct().ToList();
        need(bad.Count == 0,where + ": one sentence has no period, several have one each: " + String.Join(" | ",bad.Take(5)));
    }

    internal static void SettingsUxChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("settingsUx: " + what); };
        var en = new Locale("en","en");
        string savedDiscordId = Environment.GetEnvironmentVariable(PresenceConfig.AppIdVariable);
        Environment.SetEnvironmentVariable(PresenceConfig.AppIdVariable,"1234567890123456789");
        int rows = 0, pages = 0;
        foreach (string code in Locale.Codes) {
            var p = new Preferences { onboarded = true, language = code };
            var shell = new Shell(home,p,true) { hardware = Hardware.Sample() };
            try {
                var sections = shell.Sections();
                need(sections.SequenceEqual(SettingsNames.Where(s => s != "agents" || shell.AgentsOffered)),code + ": the pages " + String.Join(",",sections));
                need(sections.Select(s => shell.T("section_" + s)).Distinct().Count() == sections.Count,code + ": two pages with one name");
                need(!Regex.IsMatch(Tied(shell.T("cpuValue","Ryzen 9 7950X",16,32)),@"\p{Nd} \p{L}"),code + ": the cores and the threads on the line of their number");
                if (code != "en") need(sections.Count(s => shell.T("section_" + s) == en.T("section_" + s)) <= 3,code + ": the pages named in English");
                var owner = new Dictionary<string,string>();
                foreach (string name in sections) {
                    var panel = new StackPanel();
                    shell.lastPageFailure = null; shell.searchRows = new List<SearchRow>();
                    shell.BuildSection(name,panel);
                    var found = shell.searchRows; shell.searchRows = null;
                    need(shell.lastPageFailure == null && found.Count > 0,code + ": " + name + " built" + (shell.lastPageFailure == null ? "" : ": " + shell.lastPageFailure.Message));
                    foreach (var row in found) {
                        rows++;
                        need(row.Row.Parent == row.Card && row.Card != panel,code + ": " + name + ": \u00AB" + row.Caption + "\u00BB found by the search in no group");
                        need(!owner.ContainsKey(row.Caption),code + ": \u00AB" + row.Caption + "\u00BB twice, on " + (owner.ContainsKey(row.Caption) ? owner[row.Caption] : "") + " and " + name);
                        owner[row.Caption] = name;
                        need(row.Name == null || row.Caption != shell.T("section_" + name),code + ": a row of " + name + " named as its page");
                        need(!row.Caption.EndsWith(".",StringComparison.Ordinal),code + ": \u00AB" + row.Caption + "\u00BB ends with a period");
                    }
                }
                Action<string,string> at = (key,name) => need(owner.ContainsKey(shell.T(key)) && owner[shell.T(key)] == name,code + ": " + key + " on " + name);
                foreach (string key in new[]{ "language","theme","textSize","reduceTransparency","reduceMotion","expandSections","onStart","minimizeWhilePlaying","consoleNewGames" }) at(key,"general");
                foreach (string key in new[]{ "nvProfileKeep","nvHeap","nvGlobalCache","nvRepairRow","defenderExcl" }) at(key,"pc");
                foreach (string key in new[]{ "prepLevel","warmMode","preload","shadersEveryGame","diskUse.shaders","diskUse.saves","screenshots","diskUse.logs","diskUnneeded","recent","days","saveCopy" }) at(key,"storage");
                foreach (string key in new[]{ "updateChoice","updateChannel","whatsNewShow" }) at(key,"updates");
                foreach (string key in new[]{ "sessionLog","journalWindow","cardDiagnostics","mipTiming" }) at(key,"privacy");
                string host = new Uri(ProductNames.Repository).Host, sent = shell.T("nothingSent",host);
                need(sent.Contains("Discord") && shell.T("discordPresence").Contains("Discord"),code + ": what leaves the PC while Discord is on, said with the privacy text");
                need(sent.Contains(host) && !sent.Contains("GitHub"),code + ": the one site the launcher connects to");
                string kept = Environment.GetEnvironmentVariable("COROQ_LAUNCHER_DIAGNOSTICS");
                try {
                    Environment.SetEnvironmentVariable("COROQ_LAUNCHER_DIAGNOSTICS","0");
                    var alone = new StackPanel(); shell.BuildSection("privacy",alone);
                    need(shell.Sections().Contains("privacy") && LogicalAll<CheckBox>(alone).Count() == 0 && LogicalTexts(alone).Any(t => t != null && t.Contains("Discord")),
                        code + ": the privacy statement stays without the logs or a duplicate Discord switch");
                } finally { Environment.SetEnvironmentVariable("COROQ_LAUNCHER_DIAGNOSTICS",kept); }
                foreach (string key in new[]{ "aboutLauncher","aboutEngine","firstStart" }) at(key,"about");
                foreach (string key in new[]{ "streamBudget","cardBudget" }) need(!owner.ContainsKey(shell.T(key)),code + ": " + key + " belongs to a game");

                foreach (var asked in new[]{ new[]{"bench","","agentsFamilyBench"}, new[]{"bench --dry-run","","agentsFamilyRead"}, new[]{"results frames","run:20261210-184200 --zone 2","agentsFamilyRead"},
                    new[]{"settings set","","agentsFamilySettings"}, new[]{"recommend","--apply","agentsFamilySettings"}, new[]{"shots get","","agentsShots"}, new[]{"saves snapshot","","agentsFamilySaves"},
                    new[]{"mods enable","","agentsFamilyMods"}, new[]{"warmup","","agentsFamilyPrep"}, new[]{"stop-game","","agentsFamilyGame"} })
                    need(shell.AuditFamily(asked[0],asked[1]) == shell.T(asked[2]),code + ": an agent's «" + asked[0] + "» said as " + shell.AuditFamily(asked[0],asked[1]));
                need(shell.AuditFamily("recommend",AgentStore.ArgsOf(new Cli.Request { Command = "recommend", Game = "1", Apply = true })) == shell.T("agentsFamilySettings"),code + ": settings an agent applied, said as a change");
                need(shell.AuditFamily("stop",null) == null && shell.AuditFamily("",null) == null,code + ": a request without a permission keeps its own words");

                shell.page = "settings"; shell.current = null;
                foreach (string name in sections) {
                    shell.section = name; shell.lastPageFailure = null;
                    shell.LayPage(new Size(960,620));
                    need(shell.lastPageFailure == null,code + ": " + name + " laid out");
                    NeedFit(shell.sectionHost,code + ": " + name + " at 960 x 620",need);
                    NeedFit(shell.settingsTabs,code + ": the list of pages at 960 x 620",need);
                    var underRows = Below<RowGrid>(shell.sectionHost).Where(r => r.Under).Select(r => String.Join(" / ",LogicalTexts(r).Where(x => !String.IsNullOrEmpty(x)).Take(2))).ToList();
                    need(underRows.Count == 0,code + ": " + name + ": a control under its words where there is room beside them: " + String.Join(" | ",underRows));
                    NeedStops(shell.sectionHost,code + ": " + name,need);
                    shell.LayPage(new Size(853,485));
                    NeedFit(shell.sectionHost,code + ": " + name + " at 853 x 485",need);
                    NeedFit(shell.settingsTabs,code + ": the list of pages at 853 x 485",need);
                    pages++;
                }
                shell.section = "updates";
                foreach (string state in new[]{ "waiting","downloading","login","closed" }) {
                    shell.demoFeed = shell.DemoFeedOf(state); shell.LayPage(new Size(960,620));
                    NeedFit(shell.sectionHost,code + ": updates, " + state + ", at 960 x 620",need);
                    NeedStops(shell.sectionHost,code + ": updates, " + state,need);
                }
                shell.demoFeed = null;
                shell.section = "storage"; p.essentialRate = 4.6; p.prepRate = 30;
                need(shell.LevelNotes().All(n => n != null),code + ": the time of each shader level once measured");
                foreach (var size in new[]{ new Size(960,620), new Size(1280,800) }) {
                    shell.LayPage(size);
                    NeedFit(shell.sectionHost,code + ": the times of the shader levels at " + size.Width + " x " + size.Height,need);
                    int under = Below<RowGrid>(shell.sectionHost).Count(r => r.Under);
                    need(under == 0 || under == 1 && size.Width == 960,code + ": " + under + " controls under their words at " + size.Width + " x " + size.Height);
                }
                p.essentialRate = p.prepRate = 0;
                foreach (string key in new[]{ "updateBusy","updateAnnouncedHint","rollbackAskBody","rollbackBusy","rollbackVerified","rollbackDoneBody","storageBusy","chooseDestination","confirmData","confirmDriverCache",
                    "nvApplied","nvRemoved","nvKept","nvUnavailable","nvElsewhere","defenderRefused","defenderFailed","pathNotCopied","agentsInstallAskBody","agentsRemoveAskBody","agentsInstalledToast" })
                    need(WellStopped(shell.locale.Strings[key]),code + ": one sentence has no period, several have one each: " + shell.locale.Strings[key]);
                shell.section = "general"; shell.LayPage(new Size(1280,800));
                foreach (string key in new[]{ "reduceMotion","nvHeap","saveCopy","updateChannel","mipTiming","agentsShots","aboutEngine" }) {
                    if (key == "agentsShots" && !shell.AgentsOffered) continue;
                    shell.settingsSearch.Text = shell.T(key);
                    need(shell.SearchFound().Contains(shell.T(key)),code + ": the search finds " + key + " (" + String.Join(" | ",shell.SearchFound()) + ")");
                }
                need(Below<RadioButton>(shell.settingsTabs).All(t => t.IsChecked != true),code + ": no page chosen while searching");
                shell.settingsSearch.Text = "";
                need(Below<RadioButton>(shell.settingsTabs).First().IsChecked == true && LogicalTexts(shell.sectionHost).Contains(shell.T("theme")),code + ": the page back after the search");

                var calm = Logical(shell.sectionHost).OfType<CheckBox>().Single(c => NameOf(c) == shell.T("reduceMotion"));
                calm.IsChecked = true; calm.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                need(p.reduceMotion && Motion.Asked,code + ": Reduce motion taken at once");

                shell.section = "storage"; shell.RenderPage(false);
                var names = Logical(shell.sectionHost).OfType<Button>().Select(NameOf).ToList();
                need(names.Count(n => n.StartsWith(shell.T("open") + ", ",StringComparison.Ordinal)) == 6 && names.Count(n => n.StartsWith(shell.T("move").TrimEnd('\u2026') + ", ",StringComparison.Ordinal)) == 2,
                    code + ": six folders to open, two to move (" + String.Join(" | ",names) + ")");
                need(!names.Contains(shell.T("clearData")) && !names.Contains(shell.T("clearLogs")),code + ": what deletes stays in a folder's menu");
            } finally { shell.Close(); Motion.Asked = false; }
        }
        Environment.SetEnvironmentVariable(PresenceConfig.AppIdVariable,null);
        var open = new Shell(home,new Preferences { onboarded = true, language = "en", qolDiscordPresence = false },true);
        try {
            var panel = new StackPanel(); open.BuildSection("privacy",panel);
            need(!LogicalAll<CheckBox>(panel).Any(c => NameOf(c) == open.T("discordPresence")),"the privacy page has no duplicate Discord switch");
            need(LogicalTexts(panel).Any(t => t != null && t.Contains("INDICA_DISCORD_APP_ID")),"privacy text names the optional application ID");
            var discordRow = open.RowNow("qol.discord_presence");
            need(discordRow != null && discordRow.Kind == RowKind.Switch && discordRow.At == 0,"the QoL Discord switch follows the saved off choice");
        } finally { open.Close(); Environment.SetEnvironmentVariable(PresenceConfig.AppIdVariable,savedDiscordId); }
        Console.WriteLine("settingsUx: seven pages, " + rows + " rows in " + Locale.Codes.Length + " languages, each in one place; " + pages
            + " pages laid out at 960 x 620, no text cut, trimmed or over another; the search finds a row of every page; what deletes is in a menu");
    }
    internal static void NvSwitchChecks(string home) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("nvCheck: " + what); };
        int code = 0;
        NvToolProbe = line => { if (code < 0) throw new Problem("nvToolTimeout"); return new NvRun { Code = code, Output = "" }; };
        DefenderStateProbe = () => DefenderState.Unknown;
        var shell = new Shell(home,new Preferences { onboarded = true, language = "en" },false) { hardware = Hardware.Sample(), page = "settings", section = "pc" };
        var p = shell.prefs;
        try {
            Func<string,CheckBox> box = key => Logical(shell.sectionHost).OfType<CheckBox>().Single(c => NameOf(c) == shell.T(key));
            Action<string> flip = key => {
                shell.LayPage(new Size(1280,800));
                var c = box(key); c.IsChecked = c.IsChecked != true; Push(c);
                Pump(() => !shell.working,5000); shell.LayPage(new Size(1280,800));
            };
            foreach (int answer in new[]{ 0,3,1,-1 }) foreach (bool on in new[]{ true,false }) {
                code = answer;
                p.nvProfile = p.nvGlobalCache = on; p.nvGlobalCachePrevious = "0x00001000";
                bool after = answer == 0 ? !on : on;
                flip("nvProfileKeep"); flip("nvGlobalCache");
                need(p.nvProfile == after && p.nvGlobalCache == after && box("nvProfileKeep").IsChecked == after && box("nvGlobalCache").IsChecked == after,
                    "the switches after the tool's answer " + answer + ", from " + on + ": the profile " + p.nvProfile + ", the driver's cache " + p.nvGlobalCache);
                shell.SettingsSaved.GetAwaiter().GetResult();
                var kept = Preferences.Load(home);
                need(kept.nvProfile == after && kept.nvGlobalCache == after,"the answer " + answer + ", from " + on + ": what the settings keep");
            }
            code = NvProfile.ElsewhereCode; p.nvProfile = false; flip("nvProfileKeep");
            need(p.nvProfile,"applied, the engine in another profile: the switch stays on");
            code = 0; p.nvProfile = false; flip("nvProfileKeep");
            string pending = shell.T("nvPending");
            need(!LogicalTexts(shell.sectionHost).Contains(pending),"applied: nothing waits");
            Logical(shell.sectionHost).OfType<RadioButton>().Single(b => (b.Content as string) == shell.T("nvHeapGiB","2")).IsChecked = true;
            need(LogicalTexts(shell.sectionHost).Contains(pending),"another address space: the profile's row says it waits for the next game");
            shell.playing = shell.working = true; shell.LayPage(new Size(1280,800));
            bool said = new[]{ "nvProfileKeep","nvGlobalCache" }.All(key => !box(key).IsEnabled && (box(key).ToolTip as string) == shell.T("whilePlaying"));
            shell.playing = shell.working = false;
            need(said,"during a game the two switches say what they wait for");
        } finally { NvToolProbe = null; DefenderStateProbe = null; shell.Close(); }
        Console.WriteLine("nvCheck: a switch of the driver goes back when its tool is refused, fails or does not answer");
    }
    internal static void NvRepairWordsChecks(string home) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("nvRepair: " + what); };
        foreach (string code in Locale.Codes) {
            var shell = new Shell(home,new Preferences { onboarded = true, language = code },true) { hardware = Hardware.Sample() };
            try {
                shell.RepairNext(new RepairRun { Trouble = new Problem("nvToolTimeout"), Caches = 2 });
                var said = LogicalTexts(shell.toastHost).ToList();
                need(said.Contains(shell.T("failedTitle")) && !said.Contains(shell.T("done")) && said.Any(t => t.StartsWith(shell.T("nvToolTimeout"),StringComparison.Ordinal) && t.Contains(shell.T("repairCaches",2)))
                    && !said.Any(t => t.Contains("nvToolTimeout")),code + ": a repair whose NVIDIA tool did not answer: " + String.Join(" | ",said));
                shell.toastHost.Children.Clear();
                shell.RepairNext(new RepairRun { Caches = 2 });
                need(LogicalTexts(shell.toastHost).Contains(shell.T("done")),code + ": a repair that went well");
            } finally { shell.Close(); }
        }
    }
}
}
