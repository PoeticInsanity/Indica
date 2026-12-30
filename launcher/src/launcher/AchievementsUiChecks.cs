// Copyright (C) 2026 the Coroq contributors and Indica contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace Coroq {
// Synthetic checks for the offline achievements page. Every catalog, progress entry,
// name and date here is synthetic test data only; nothing in this file is production data.
internal sealed partial class Shell {
    sealed class AchTestDefinition : IAchievementsUiDefinition {
        internal int id;
        internal string name, description, category = "synthetic", source = "synthetic-test-only";
        internal int target = 100;
        internal bool hidden;
        public int Id { get { return id; } }
        public string Name { get { return name; } }
        public string Description { get { return description; } }
        public int Target { get { return target; } }
        public bool Hidden { get { return hidden; } }
        public string Category { get { return category; } }
        public string SourceRef { get { return source; } }
    }
    sealed class AchTestCatalog : IAchievementsUiCatalog {
        internal int schema = 1;
        internal string titleId = "7952987A";
        internal readonly List<IAchievementsUiDefinition> achievements = new List<IAchievementsUiDefinition>();
        public int Schema { get { return schema; } }
        public string TitleId { get { return titleId; } }
        public IList<IAchievementsUiDefinition> Achievements { get { return achievements; } }
    }
    sealed class AchTestEntry : IAchievementsUiEntry {
        internal int percent;
        internal string unlockedAtUtc, lastObservedAtUtc = "2026-12-26T20:00:00Z";
        internal long revision = 1;
        public int Percent { get { return percent; } }
        public string UnlockedAtUtc { get { return unlockedAtUtc; } }
        public string LastObservedAtUtc { get { return lastObservedAtUtc; } }
        public long Revision { get { return revision; } }
    }
    sealed class AchTestSnapshot : IAchievementsUiSnapshot {
        internal string titleId = "7952987A", profileId = "default", status = "Missing", health = "Healthy", note = null;
        internal readonly Dictionary<int, IAchievementsUiEntry> entries = new Dictionary<int, IAchievementsUiEntry>();
        public string TitleId { get { return titleId; } }
        public string ProfileId { get { return profileId; } }
        public string Status { get { return status; } }
        public string Health { get { return health; } }
        public string Note { get { return note; } }
        public IDictionary<int, IAchievementsUiEntry> Entries { get { return entries; } }
    }

    static AchTestCatalog AchSyntheticCatalog() {
        var c = new AchTestCatalog();
        c.achievements.Add(new AchTestDefinition { id = 1, name = "Synthetic First Steps", description = "Synthetic visible locked description." });
        c.achievements.Add(new AchTestDefinition { id = 2, name = "Synthetic Road Trip", description = "Synthetic visible in-progress description." });
        c.achievements.Add(new AchTestDefinition { id = 3, name = "Synthetic City Tour", description = "Synthetic visible completed description." });
        c.achievements.Add(new AchTestDefinition { id = 4, name = "SECRET LOCKED TITLE", description = "SECRET LOCKED DESCRIPTION", hidden = true });
        c.achievements.Add(new AchTestDefinition { id = 5, name = "SECRET PROGRESS TITLE", description = "SECRET PROGRESS DESCRIPTION", hidden = true });
        c.achievements.Add(new AchTestDefinition { id = 6, name = "SECRET REVEALED TITLE", description = "SECRET REVEALED DESCRIPTION", hidden = true });
        c.achievements.Add(new AchTestDefinition { id = 7, name = "Synthetic Unknown Date", description = "Synthetic completed without an observed unlock event." });
        return c;
    }
    static AchTestSnapshot AchSyntheticSnapshot() {
        var s = new AchTestSnapshot { status = "Ok", health = "Healthy" };
        s.entries[2] = new AchTestEntry { percent = 40 };
        s.entries[3] = new AchTestEntry { percent = 100, unlockedAtUtc = "2026-12-20T18:30:00Z" };
        s.entries[4] = new AchTestEntry { percent = 0 };
        s.entries[5] = new AchTestEntry { percent = 50 };
        s.entries[6] = new AchTestEntry { percent = 100, unlockedAtUtc = "2026-12-21T09:15:00Z" };
        s.entries[7] = new AchTestEntry { percent = 100, unlockedAtUtc = null };
        return s;
    }
    static AchTestSnapshot AchEmptySnapshot() {
        return new AchTestSnapshot { status = "Missing", health = "Healthy" };
    }

    static Dictionary<string,string> AchLocaleStrings(string code) {
        using (var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream(code + ".json"))
        using (var reader = new StreamReader(stream))
            return Files.Json.Deserialize<Dictionary<string,string>>(reader.ReadToEnd());
    }

    static List<string> AchArgs(string text) {
        var found = new List<string>();
        if (text == null) return found;
        foreach (Match m in Regex.Matches(text,@"\{[0-9]+\}")) if (!found.Contains(m.Value)) found.Add(m.Value);
        found.Sort(StringComparer.Ordinal);
        return found;
    }

    static List<string> AchItemStrings(object item) {
        var said = new List<string>();
        foreach (FieldInfo field in item.GetType().GetFields(BindingFlags.Instance | BindingFlags.NonPublic | BindingFlags.Public)) {
            if (field.FieldType != typeof(string)) continue;
            string value = field.GetValue(item) as string;
            if (value != null) said.Add(value);
        }
        foreach (PropertyInfo prop in item.GetType().GetProperties(BindingFlags.Instance | BindingFlags.NonPublic | BindingFlags.Public)) {
            if (prop.PropertyType != typeof(string) || prop.GetIndexParameters().Length != 0) continue;
            string value = prop.GetValue(item,null) as string;
            if (value != null) said.Add(value);
        }
        return said;
    }

    static FrameworkElement AchHost(Shell shell,AchievementsUiModel model,Size size,out Grid host) {
        shell.PublishLook();
        var page = shell.AchievementsPage(model);
        host = new Grid { Width = size.Width, Height = size.Height, Background = shell.P("Page"), Resources = shell.Resources };
        host.Children.Add(page);
        for (int pass = 0; pass < 2; pass++) {
            host.Measure(size); host.Arrange(new Rect(0,0,size.Width,size.Height)); host.UpdateLayout();
        }
        return page;
    }

    static List<FrameworkElement> AchRows(DependencyObject root) {
        return LogicalAll<FrameworkElement>(root).Where(e => e is Plate && ((Plate)e).Tag is AchievementsUiItem).ToList();
    }

    static List<string> AchAllStrings(DependencyObject root) {
        var said = new List<string>();
        foreach (DependencyObject node in Logical(root)) {
            var words = node as TextBlock;
            if (words != null && words.Text != null) said.Add(words.Text);
            var box = node as TextBox;
            if (box != null && box.Text != null) said.Add(box.Text);
            var button = node as ButtonBase;
            if (button != null && button.Content is string) said.Add((string)button.Content);
            string name = AutomationProperties.GetName(node);
            string help = AutomationProperties.GetHelpText(node);
            string status = AutomationProperties.GetItemStatus(node);
            if (!String.IsNullOrEmpty(name)) said.Add(name);
            if (!String.IsNullOrEmpty(help)) said.Add(help);
            if (!String.IsNullOrEmpty(status)) said.Add(status);
            var fe = node as FrameworkElement;
            if (fe != null) {
                if (fe.ToolTip is string) said.Add((string)fe.ToolTip);
                else if (fe.ToolTip is TextBlock) said.Add(((TextBlock)fe.ToolTip).Text);
            }
        }
        return said;
    }
    static bool AchAnySays(IEnumerable<string> said,string text) {
        foreach (string line in said) if (line != null && line.IndexOf(text,StringComparison.Ordinal) >= 0) return true;
        return false;
    }
    static RadioButton AchFilterRadio(DependencyObject root,string label) {
        foreach (RadioButton option in LogicalAll<RadioButton>(root)) {
            if (option.Content is string && String.Equals((string)option.Content,label,StringComparison.Ordinal)) return option;
            if (String.Equals(AutomationProperties.GetName(option),label,StringComparison.Ordinal)) return option;
        }
        return null;
    }

    static Grid AchPreviewHost(Shell shell,AchievementsUiModel model,Size size) {
        shell.PublishLook();
        var page = shell.AchievementsPage(model);
        var host = new Grid { Width = size.Width, Height = size.Height, Background = shell.P("Page"), Resources = shell.Resources };
        var dock = new DockPanel { LastChildFill = true };
        var bannerText = new TextBlock { Text = "SYNTHETIC PREVIEW \u2014 NOT PRODUCT DATA", Foreground = shell.P("Amber"),
            FontSize = 13, FontWeight = FontWeights.SemiBold, VerticalAlignment = VerticalAlignment.Center };
        var banner = new Border { Background = shell.P("AmberSoft"), Padding = new Thickness(16,7,16,7), Child = bannerText };
        DockPanel.SetDock(banner,Dock.Top);
        dock.Children.Add(banner);
        dock.Children.Add(page);
        host.Children.Add(dock);
        for (int pass = 0; pass < 2; pass++) {
            host.Measure(size); host.Arrange(new Rect(0,0,size.Width,size.Height)); host.UpdateLayout();
        }
        return host;
    }

    static void AchPreviewShot(FrameworkElement element,string file) {
        for (int pass = 0; pass < 3; pass++) {
            element.UpdateLayout();
            element.Measure(new Size(element.Width,element.Height));
            element.Arrange(new Rect(0,0,element.Width,element.Height));
        }
        var bitmap = new RenderTargetBitmap((int)element.Width,(int)element.Height,96,96,PixelFormats.Pbgra32);
        bitmap.Render(element);
        var png = new PngBitmapEncoder(); png.Frames.Add(BitmapFrame.Create(bitmap));
        using (var stream = File.Create(file)) png.Save(stream);
    }

    static void AchievementsUiWritePreview(string home,string outDir) {
        Directory.CreateDirectory(outDir);
        var images = new List<string>();
        var views = new List<string>();
        DateTime noon = new DateTime(2026,12,26,12,0,0);
        Action<Shell,AchievementsUiModel,Size,string,string,string,string> shot = delegate(Shell s,AchievementsUiModel model,Size size,string file,string theme,string state,string description) {
            AchPreviewShot(AchPreviewHost(s,model,size),Path.Combine(outDir,file));
            var info = new FileInfo(Path.Combine(outDir,file));
            if (!info.Exists || info.Length < 1000) throw new InvalidOperationException("achievementsPreview: missing or empty " + file);
            images.Add(file);
            views.Add("    {\"file\": \"" + file + "\", \"theme\": \"" + theme + "\", \"size\": \"" + (int)size.Width + "x" + (int)size.Height
                + "\", \"state\": \"" + state + "\", \"note\": \"" + description + "\"}");
        };

        var darkPrefs = new Preferences { onboarded = true, language = "en", theme = "dark" };
        var dark = new Shell(home,darkPrefs,true);
        try {
            dark.PublishLook();
            shot(dark,AchievementsUiModel.Build(AchSyntheticCatalog(),AchSyntheticSnapshot(),dark.locale,noon),
                new Size(1280,1240),"synthetic-achievements-dark.png","dark","full synthetic snapshot",
                "7 synthetic entries: visible and hidden, locked/in-progress/completed, known and unknown unlock dates");
            shot(dark,AchievementsUiModel.Build(AchSyntheticCatalog(),AchEmptySnapshot(),dark.locale,noon),
                new Size(1280,1240),"synthetic-achievements-no-progress-dark.png","dark","no local progress",
                "synthetic catalog with an empty snapshot: 0 of 7 completed, all locked, no-progress note");
            shot(dark,AchievementsUiModel.Build(null,null,dark.locale,noon),
                new Size(1280,620),"synthetic-achievements-empty-catalog-dark.png","dark","empty catalog",
                "no catalog: honest empty state with no rows, filters, counts or progress bar");
        } finally { dark.Close(); }

        var lightPrefs = new Preferences { onboarded = true, language = "en", theme = "light" };
        var light = new Shell(home,lightPrefs,true);
        try {
            light.PublishLook();
            shot(light,AchievementsUiModel.Build(AchSyntheticCatalog(),AchSyntheticSnapshot(),light.locale,noon),
                new Size(1280,1240),"synthetic-achievements-light.png","light","full synthetic snapshot",
                "same synthetic snapshot in the light theme");
        } finally { light.Close(); }

        var manifest = new StringBuilder();
        manifest.Append("{\n");
        manifest.Append("  \"format\": \"indica-achievements-ui-synthetic-preview\",\n");
        manifest.Append("  \"synthetic\": true,\n");
        manifest.Append("  \"product_data\": false,\n");
        manifest.Append("  \"label\": \"SYNTHETIC ONLY - not production catalog, not real progress\",\n");
        manifest.Append("  \"note\": \"Offscreen renders of synthetic test definitions only; every image carries the SYNTHETIC PREVIEW banner. No real achievement names, IDs, progress, unlock dates or profile data are used.\",\n");
        manifest.Append("  \"locale\": \"en\",\n");
        manifest.Append("  \"images\": [");
        for (int i = 0; i < images.Count; i++) {
            if (i > 0) manifest.Append(", ");
            manifest.Append("\"").Append(images[i]).Append("\"");
        }
        manifest.Append("],\n  \"views\": [\n");
        for (int i = 0; i < views.Count; i++) {
            manifest.Append(views[i]);
            manifest.Append(i + 1 < views.Count ? ",\n" : "\n");
        }
        manifest.Append("  ]\n}\n");
        string manifestPath = Path.Combine(outDir,"synthetic-preview.json");
        File.WriteAllText(manifestPath,manifest.ToString(),new UTF8Encoding(false));
        var parsed = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(manifestPath));
        if (parsed == null || !parsed.ContainsKey("images") || !parsed.ContainsKey("views"))
            throw new InvalidOperationException("achievementsPreview: manifest did not parse");
    }

    internal static void AchievementsUiChecks(string home) {
        bool still = Motion.Still;
        var rendering = RenderOptions.ProcessRenderMode;
        string savedGate = Environment.GetEnvironmentVariable(AchievementsUiHost.GateVariable);
        Func<IAchievementsUiCatalog> savedCatalog = AchievementsUiHost.CatalogProvider;
        Func<IAchievementsUiSnapshot> savedSnapshot = AchievementsUiHost.SnapshotProvider;
        string root = Path.Combine(Path.GetTempPath(),"indica-ach-ui-" + Guid.NewGuid().ToString("N"));
        try {
            RenderOptions.ProcessRenderMode = System.Windows.Interop.RenderMode.SoftwareOnly;
            UiContext();
            Motion.Still = true;
            Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("achievementsUi: " + what); };
            Directory.CreateDirectory(root);

            // 1. Locale files: keys and placeholder parity across every bundled locale (all 9 files).
            string[] expectedLocales = { "en","fr","es","de","it","pt-BR","ru","pl","zh-CN" };
            need(InterfaceLanguages.Bundled.OrderBy(c => c,StringComparer.Ordinal).SequenceEqual(expectedLocales.OrderBy(c => c,StringComparer.Ordinal)),
                "bundled locale set is the verified 9-locale set (" + String.Join(",",InterfaceLanguages.Bundled) + ")");
            need(Locale.Codes.All(c => InterfaceLanguages.Bundled.Contains(c)),"active locale codes are bundled");
            need(AchievementsUiModel.Keys.Distinct(StringComparer.Ordinal).Count() == AchievementsUiModel.Keys.Length,"no duplicate achievement locale keys in test list");
            var localeStrings = new Dictionary<string,Dictionary<string,string>>();
            foreach (string code in InterfaceLanguages.Bundled) {
                Dictionary<string,string> strings = AchLocaleStrings(code);
                need(strings != null,code + ": main locale resource is readable");
                localeStrings[code] = strings;
            }
            Dictionary<string,string> englishStrings = localeStrings["en"];
            foreach (string key in AchievementsUiModel.Keys) {
                string value;
                need(englishStrings.TryGetValue(key,out value) && !String.IsNullOrWhiteSpace(value),"missing English " + key);
                need(!value.Contains("\u00a0\u00a0") && !value.Contains("\n") && !value.Contains("\r"),"English " + key + " has stray whitespace");
            }
            foreach (string code in InterfaceLanguages.Bundled) {
                Dictionary<string,string> strings = localeStrings[code];
                foreach (string key in AchievementsUiModel.Keys) {
                    string value;
                    need(strings.TryGetValue(key,out value) && !String.IsNullOrWhiteSpace(value),code + ": missing or empty " + key);
                    need(AchArgs(value).SequenceEqual(AchArgs(englishStrings[key])),
                        code + ": placeholders of " + key + " are [" + String.Join(",",AchArgs(value)) + "] not [" + String.Join(",",AchArgs(englishStrings[key])) + "]");
                    need(value.IndexOf("Coroq",StringComparison.OrdinalIgnoreCase) < 0 && value.IndexOf("Darner",StringComparison.OrdinalIgnoreCase) < 0,
                        code + ": " + key + " names an excluded product");
                }
            }
            var english = new Locale("en","en");
            foreach (string key in AchievementsUiModel.Keys)
                need(english.Strings.ContainsKey(key) && english.Strings[key] == englishStrings[key],"embedded Locale matches locale file for " + key);

            // 2. Model logic: honest empty, missing snapshot, synthetic snapshot, hidden masking and dates.
            var catalog = AchSyntheticCatalog();
            var snapshot = AchSyntheticSnapshot();
            var now = new DateTime(2026,12,26,12,0,0);
            string[] lockedSecrets = { "SECRET LOCKED TITLE","SECRET LOCKED DESCRIPTION","SECRET PROGRESS TITLE","SECRET PROGRESS DESCRIPTION" };
            string[] allSecrets = { "SECRET LOCKED TITLE","SECRET LOCKED DESCRIPTION","SECRET PROGRESS TITLE","SECRET PROGRESS DESCRIPTION","SECRET REVEALED TITLE","SECRET REVEALED DESCRIPTION" };

            var missingCatalog = AchievementsUiModel.Build(null,snapshot,english,now);
            need(missingCatalog.EmptyCatalog && !missingCatalog.DataWarning && !missingCatalog.CatalogInvalid && missingCatalog.Total == 0 && missingCatalog.Completed == 0 && missingCatalog.Items.Count == 0 && missingCatalog.Filters.Count == 0 && !missingCatalog.HasLocalProgress,
                "null catalog is an honest empty state with no filters, warning or fake progress");
            var emptyCatalog = AchievementsUiModel.Build(new AchTestCatalog(),snapshot,english,now);
            need(emptyCatalog.EmptyCatalog && !emptyCatalog.DataWarning && !emptyCatalog.CatalogInvalid && emptyCatalog.Total == 0 && !emptyCatalog.HasLocalProgress,
                "empty catalog is an honest empty state without a data warning");
            var badSchema = new AchTestCatalog(); badSchema.schema = 2; badSchema.achievements.Add(catalog.achievements[0]);
            var invalidCatalog = AchievementsUiModel.Build(badSchema,snapshot,english,now);
            need(invalidCatalog.EmptyCatalog && invalidCatalog.CatalogInvalid && invalidCatalog.DataWarning && invalidCatalog.Total == 0,
                "unknown catalog schema refuses to fabricate progress");

            var full = AchievementsUiModel.Build(catalog,snapshot,english,now);
            need(!full.EmptyCatalog && !full.DataWarning && full.Total == 7 && full.Completed == 3 && full.InProgress == 2 && full.Locked == 2,
                "full synthetic counts 7 total, 3 completed, 2 in progress, 2 locked (" + full.Total + "/" + full.Completed + "/" + full.InProgress + "/" + full.Locked + ")");
            need(full.HasLocalProgress && full.SummaryText == english.T("achSummary",3,7),"summary text comes from real counts");
            need(Math.Abs(full.CompletionFraction - 3.0 / 7.0) < 1e-12,"overall progress fraction equals completed/total");
            need(full.Filters.SequenceEqual(new[]{ AchievementsUiFilter.All,AchievementsUiFilter.InProgress,AchievementsUiFilter.Completed,AchievementsUiFilter.Locked }),
                "filters order All/In progress/Completed/Locked");
            need(full.Filtered(AchievementsUiFilter.All).Count == 7 && full.Filtered(AchievementsUiFilter.InProgress).Count == 2
                && full.Filtered(AchievementsUiFilter.Completed).Count == 3 && full.Filtered(AchievementsUiFilter.Locked).Count == 2,
                "filter counts derive from snapshot/catalog and preserve catalog order");
            need(full.Filtered(AchievementsUiFilter.All).Select(i => i.Id).SequenceEqual(new[]{ 1,2,3,4,5,6,7 }),"catalog order preserved in All filter");
            var i1 = full.Items[0]; var i2 = full.Items[1]; var i3 = full.Items[2]; var i4 = full.Items[3]; var i5 = full.Items[4]; var i6 = full.Items[5]; var i7 = full.Items[6];
            need(i1.Locked && i1.Percent == 0 && i1.PercentValid && !i1.Masked && !i1.HasUnlockedLine && i1.StatusText == english.T("achStatusLocked") && i1.PercentText == english.T("achPercent",0),
                "locked visible item has real 0 percent and locked status");
            need(i2.InProgress && i2.Percent == 40 && !i2.Completed && i2.PercentText == english.T("achPercent",40) && i2.StatusText == english.T("achStatusInProgress"),
                "in-progress item status and percent come from real data");
            need(i2.AutomationText == english.T("achItemAutomation",i2.DisplayName,english.T("achPercent",40),english.T("achStatusInProgress"))
                && i2.ProgressAutomationText == english.T("achProgressName",i2.DisplayName,40),"item accessible labels carry real name/percent/status");
            need(i3.Completed && i3.DateKnown && i3.UnlockedText == english.T("achUnlockedOn",english.Day(new DateTime(2026,12,20,18,30,0,DateTimeKind.Utc).ToLocalTime(),now)),
                "known unlock date is localized");
            need(i4.Hidden && i4.Locked && i4.Masked && !i4.Revealed && i4.DisplayName == english.T("achHiddenTitle") && i4.DisplayDescription == english.T("achHiddenDescription"),
                "locked hidden item is masked");
            need(i5.Hidden && i5.InProgress && i5.Masked && i5.DisplayName == english.T("achHiddenTitle") && i5.DisplayDescription == english.T("achHiddenDescription"),
                "in-progress hidden item stays masked until completed");
            need(i6.Hidden && i6.Completed && !i6.Masked && i6.Revealed && i6.DisplayName == "SECRET REVEALED TITLE" && i6.DisplayDescription == "SECRET REVEALED DESCRIPTION",
                "completed hidden item reveals original text");
            need(i7.Completed && !i7.DateKnown && i7.UnlockedText == english.T("achDateUnknown") && !i7.UnlockedText.Contains("2026"),
                "completed item without observed event says date unknown, never a date");
            need(i6.AutomationText.Contains("SECRET REVEALED TITLE") && i6.ProgressAutomationText.Contains("SECRET REVEALED TITLE"),
                "completed hidden accessible labels reveal original text");
            foreach (var masked in full.Items.Where(i => i.Masked)) {
                string flat = String.Join("\n",AchItemStrings(masked).ToArray());
                foreach (string secret in lockedSecrets) need(flat.IndexOf(secret,StringComparison.Ordinal) < 0,"masked item " + masked.Id + " retains no original spoiler: " + secret);
                need(flat.IndexOf("Hidden achievement",StringComparison.Ordinal) >= 0,"masked item " + masked.Id + " carries generic hidden copy");
            }

            var empty = AchievementsUiModel.Build(catalog,AchEmptySnapshot(),english,now);
            need(empty.Total == 7 && empty.Completed == 0 && empty.InProgress == 0 && empty.Locked == 7 && !empty.HasLocalProgress && !empty.DataWarning && !empty.SnapshotMissing,
                "empty snapshot: 0 completed, all 7 locked, no fake progress or warning");
            need(empty.SummaryText == english.T("achSummary",0,7) && empty.CompletionFraction == 0.0,"empty snapshot summary is honestly 0 of 7");
            need(empty.Filters.SequenceEqual(new[]{ AchievementsUiFilter.All,AchievementsUiFilter.InProgress,AchievementsUiFilter.Completed,AchievementsUiFilter.Locked }),
                "empty snapshot keeps Locked filter because catalog entries are unstarted");
            need(empty.Items[5].Masked && !empty.Items[5].Revealed && empty.Filtered(AchievementsUiFilter.Locked).Count == 7 && empty.Filtered(AchievementsUiFilter.Completed).Count == 0,
                "empty snapshot filters honest and hidden item masked");
            var nullSnapshot = AchievementsUiModel.Build(catalog,null,english,now);
            need(nullSnapshot.SnapshotMissing && nullSnapshot.Completed == 0 && nullSnapshot.Total == 7 && !nullSnapshot.HasLocalProgress && !nullSnapshot.DataWarning,
                "null snapshot is treated as no local progress, never as fake completion");

            var mismatchSnap = AchSyntheticSnapshot(); mismatchSnap.titleId = "DEADBEEF";
            var mismatch = AchievementsUiModel.Build(catalog,mismatchSnap,english,now);
            need(mismatch.DataWarning && mismatch.Completed == 0 && mismatch.InProgress == 0 && mismatch.Total == 7 && !mismatch.HasLocalProgress,
                "snapshot title mismatch ignores foreign progress and warns");
            var blankTitleSnap = AchSyntheticSnapshot(); blankTitleSnap.titleId = "";
            var blankTitle = AchievementsUiModel.Build(catalog,blankTitleSnap,english,now);
            need(blankTitle.DataWarning && blankTitle.Completed == 0 && blankTitle.Total == 7 && !blankTitle.HasLocalProgress,
                "snapshot with missing title is ignored and warned");
            var blankEmptySnap = AchEmptySnapshot(); blankEmptySnap.titleId = "";
            var blankEmpty = AchievementsUiModel.Build(catalog,blankEmptySnap,english,now);
            need(!blankEmpty.DataWarning && blankEmpty.Total == 7 && blankEmpty.Completed == 0 && !blankEmpty.HasLocalProgress,
                "missing snapshot with blank title and no entries is still an honest empty state");
            var nullEntrySnap = AchEmptySnapshot(); nullEntrySnap.entries[2] = null;
            var nullEntry = AchievementsUiModel.Build(catalog,nullEntrySnap,english,now);
            need(nullEntry.DataWarning && nullEntry.Completed == 0 && nullEntry.Total == 7 && !nullEntry.HasLocalProgress,
                "null snapshot entry is warned about and never counted as progress");
            var noTitleCat = AchSyntheticCatalog(); noTitleCat.titleId = "";
            var noTitle = AchievementsUiModel.Build(noTitleCat,AchEmptySnapshot(),english,now);
            need(noTitle.DataWarning && noTitle.Total == 7 && noTitle.Completed == 0,"catalog without title id warns and never fabricates progress");
            var unknownSnap = AchSyntheticSnapshot(); unknownSnap.entries[999] = new AchTestEntry { percent = 100 };
            var unknown = AchievementsUiModel.Build(catalog,unknownSnap,english,now);
            need(unknown.Total == 7 && unknown.Completed == 3 && unknown.DataWarning && unknown.Items.All(i => i.Id != 999),
                "unknown snapshot ID is rejected from the page and warns");
            var badPercentSnap = AchSyntheticSnapshot(); badPercentSnap.entries[1] = new AchTestEntry { percent = 150 };
            badPercentSnap.entries[2] = new AchTestEntry { percent = -5 };
            var badPercent = AchievementsUiModel.Build(catalog,badPercentSnap,english,now);
            need(badPercent.DataWarning && badPercent.Completed == 3 && badPercent.InProgress == 1 && badPercent.Locked == 3
                && badPercent.Items[0].Percent == 0 && badPercent.Items[0].Locked && !badPercent.Items[0].PercentValid
                && badPercent.Items[1].Percent == 0 && badPercent.Items[1].Locked && !badPercent.Items[1].PercentValid
                && badPercent.Items[4].Percent == 50,"invalid percent is not shown as progress and warns");
            var unhealthy = AchSyntheticSnapshot(); unhealthy.status = "Corrupt";
            need(AchievementsUiModel.Build(catalog,unhealthy,english,now).DataWarning,"corrupt snapshot exposes the localized data warning");
            var unsupported = AchSyntheticSnapshot(); unsupported.status = "NewerSchema"; unsupported.health = "Refused";
            need(AchievementsUiModel.Build(catalog,unsupported,english,now).DataWarning,"newer schema / refused snapshot exposes the localized data warning");
            var missingOk = AchSyntheticSnapshot(); missingOk.status = "Missing"; missingOk.health = "Healthy";
            need(!AchievementsUiModel.Build(catalog,missingOk,english,now).DataWarning,"missing snapshot status is benign when health is healthy");

            // 2b. Date handling: strict ISO-8601 UTC, offsets, unknown, corrupt and non-completed dates.
            var dateCat = new AchTestCatalog();
            dateCat.achievements.Add(new AchTestDefinition { id = 1, name = "Synthetic Date One", description = "Synthetic date test." });
            dateCat.achievements.Add(new AchTestDefinition { id = 2, name = "Synthetic Date Two", description = "Synthetic date test." });
            var dateSnap = new AchTestSnapshot { status = "Ok", health = "Healthy" };
            dateSnap.entries[1] = new AchTestEntry { percent = 100, unlockedAtUtc = "2025-05-04T12:00:00Z" };
            dateSnap.entries[2] = new AchTestEntry { percent = 100, unlockedAtUtc = "2026-12-20T20:30:00+02:00" };
            var dated = AchievementsUiModel.Build(dateCat,dateSnap,english,now);
            string priorYear = english.T("achUnlockedOn",english.Day(new DateTime(2025,5,4,12,0,0,DateTimeKind.Utc).ToLocalTime(),now));
            string offsetDate = english.T("achUnlockedOn",english.Day(new DateTime(2026,12,20,18,30,0,DateTimeKind.Utc).ToLocalTime(),now));
            need(!dated.DataWarning && dated.Completed == 2 && dated.Items[0].DateKnown && dated.Items[0].UnlockedText == priorYear && priorYear.IndexOf("2025",StringComparison.Ordinal) >= 0,
                "previous-year unlock date is formatted with the year");
            need(dated.Items[1].DateKnown && dated.Items[1].UnlockedText == offsetDate,"ISO-8601 UTC offset unlock date converts to local day without guessing");
            foreach (string bad in new[]{ "2026-12-20","2026-02-30T10:00:00Z","yesterday","2026-12-20T10:00:00","2026-13-01T10:00:00Z" }) {
                var badDateSnap = new AchTestSnapshot { status = "Ok", health = "Healthy" };
                badDateSnap.entries[1] = new AchTestEntry { percent = 100, unlockedAtUtc = bad };
                var badDate = AchievementsUiModel.Build(dateCat,badDateSnap,english,now);
                need(badDate.DataWarning && badDate.Completed == 1 && !badDate.Items[0].DateKnown && badDate.Items[0].UnlockedText == english.T("achDateUnknown") && badDate.Items[0].UnlockedText.IndexOf("2026",StringComparison.Ordinal) < 0,
                    "invalid non-null unlock date '" + bad + "' shows localized unknown date and never invents a date");
            }
            var blankDateSnap = new AchTestSnapshot { status = "Ok", health = "Healthy" };
            blankDateSnap.entries[1] = new AchTestEntry { percent = 100, unlockedAtUtc = "  " };
            var blankDate = AchievementsUiModel.Build(dateCat,blankDateSnap,english,now);
            need(!blankDate.DataWarning && blankDate.Items[0].Completed && !blankDate.Items[0].DateKnown && blankDate.Items[0].UnlockedText == english.T("achDateUnknown"),
                "blank unlock date is treated as missing date, not corrupt data");
            var progressWithDateSnap = new AchTestSnapshot { status = "Ok", health = "Healthy" };
            progressWithDateSnap.entries[1] = new AchTestEntry { percent = 50, unlockedAtUtc = "2026-12-20T18:30:00Z" };
            var progressWithDate = AchievementsUiModel.Build(dateCat,progressWithDateSnap,english,now);
            need(progressWithDate.Items[0].InProgress && !progressWithDate.Items[0].HasUnlockedLine && !progressWithDate.Items[0].DateKnown && progressWithDate.Completed == 0,
                "non-completed entry never shows an unlock date line");

            // 2c. Catalog edge cases: all completed (no Locked filter), duplicate/bad IDs, unknown ids warning only.
            var allDoneSnap = new AchTestSnapshot { status = "Ok", health = "Healthy" };
            foreach (var def in catalog.achievements) allDoneSnap.entries[def.Id] = new AchTestEntry { percent = 100, unlockedAtUtc = "2026-12-20T18:30:00Z" };
            var allDone = AchievementsUiModel.Build(catalog,allDoneSnap,english,now);
            need(allDone.Total == 7 && allDone.Completed == 7 && allDone.Locked == 0 && allDone.InProgress == 0 && allDone.HasLocalProgress
                && allDone.CompletionFraction == 1.0 && allDone.Filters.SequenceEqual(new[]{ AchievementsUiFilter.All,AchievementsUiFilter.InProgress,AchievementsUiFilter.Completed }),
                "Locked filter is absent when no catalog entry is unstarted; completed fraction is 1");
            var dupCat = new AchTestCatalog();
            dupCat.achievements.Add(new AchTestDefinition { id = 1, name = "Synthetic Duplicate One", description = "Synthetic duplicate test." });
            dupCat.achievements.Add(new AchTestDefinition { id = 1, name = "Synthetic Duplicate Two", description = "Synthetic duplicate test." });
            dupCat.achievements.Add(null);
            dupCat.achievements.Add(new AchTestDefinition { id = 0, name = "Synthetic Bad Id", description = "Synthetic bad id test." });
            var dup = AchievementsUiModel.Build(dupCat,null,english,now);
            need(dup.DataWarning && dup.Total == 1 && dup.Items.Count == 1 && dup.Completed == 0,"null, non-positive and duplicate catalog IDs are skipped with a data warning");

            // 3. Offscreen page construction and visible behavior (synthetic only).
            var prefs = new Preferences { onboarded = true, language = "en", theme = "dark" };
            var shell = new Shell(root,prefs,true);
            try {
                Grid host;
                FrameworkElement page = AchHost(shell,full,new Size(1280,800),out host);
                need(shell.dark,"dark preview shell resolves the dark theme");
                need(page is ScrollViewer && ((ScrollViewer)page).VerticalScrollBarVisibility == ScrollBarVisibility.Auto
                    && ((ScrollViewer)page).HorizontalScrollBarVisibility == ScrollBarVisibility.Disabled,
                    "achievements page is a vertically scrolling column without horizontal scrolling");
                NeedFit(host,"full synthetic page at 1280 x 800",need);
                var rows = AchRows(host);
                need(rows.Count == 7,"full page renders 7 synthetic rows (" + rows.Count + ")");
                var said = AchAllStrings(host);
                need(AchAnySays(said,shell.T("achTitle")) && AchAnySays(said,shell.T("achLocalNote")) && AchAnySays(said,shell.T("achSummary",3,7)),
                    "hero shows localized title, local-only note and real summary");
                need(AchAnySays(said,shell.T("achPercent",40)) && AchAnySays(said,shell.T("achStatusInProgress")),"visible in-progress percent and status");
                need(AchAnySays(said,shell.T("achUnlockedOn",english.Day(new DateTime(2026,12,20,18,30,0,DateTimeKind.Utc).ToLocalTime(),now))),"known unlock date visible");
                need(AchAnySays(said,shell.T("achDateUnknown")),"unknown unlock date copy visible");
                need(AchAnySays(said,shell.T("achHiddenTitle")) && AchAnySays(said,shell.T("achHiddenDescription")) && AchAnySays(said,"SECRET REVEALED TITLE") && AchAnySays(said,"SECRET REVEALED DESCRIPTION"),
                    "hidden masking and completed reveal visible");
                foreach (string secret in lockedSecrets) need(!AchAnySays(said,secret),"locked/in-progress hidden spoiler leaks nowhere: " + secret);

                var hiddenLocked = rows.First(r => ((AchievementsUiItem)((Plate)r).Tag).Id == 4);
                string hiddenTitle = shell.T("achHiddenTitle"), hiddenDesc = shell.T("achHiddenDescription");
                need(AutomationProperties.GetName(hiddenLocked) == shell.T("achItemAutomation",hiddenTitle,shell.T("achPercent",0),shell.T("achStatusLocked"))
                    && !AutomationProperties.GetName(hiddenLocked).Contains("SECRET LOCKED"),
                    "locked hidden row automation name is masked and carries real percent/status");
                need(AutomationProperties.GetHelpText(hiddenLocked) == hiddenDesc && (string)hiddenLocked.ToolTip == hiddenDesc
                    && AutomationProperties.GetItemStatus(hiddenLocked) == shell.T("achStatusLocked"),
                    "locked hidden row masks help text, tooltip and item status");
                need(!((FrameworkElement)hiddenLocked).Focusable,"row plate is not a spurious keyboard stop");
                var hiddenProgress = rows.First(r => ((AchievementsUiItem)((Plate)r).Tag).Id == 5);
                need(AutomationProperties.GetName(hiddenProgress).Contains(hiddenTitle) && (string)hiddenProgress.ToolTip == hiddenDesc
                    && !AutomationProperties.GetName(hiddenProgress).Contains("SECRET PROGRESS"),"in-progress hidden row masks name, automation and tooltip");
                var revealedRow = rows.First(r => ((AchievementsUiItem)((Plate)r).Tag).Id == 6);
                need(AutomationProperties.GetName(revealedRow) == shell.T("achItemAutomation","SECRET REVEALED TITLE",shell.T("achPercent",100),shell.T("achStatusCompleted")),
                    "completed hidden row automation name reveals original title with percent/status");
                need(AutomationProperties.GetHelpText(revealedRow) == "SECRET REVEALED DESCRIPTION" && (string)revealedRow.ToolTip == "SECRET REVEALED DESCRIPTION"
                    && AutomationProperties.GetItemStatus(revealedRow) == shell.T("achStatusCompleted"),
                    "completed hidden row reveals description in help text and tooltip");
                need(LogicalAll<FrameworkElement>(host).Any(e => AutomationProperties.GetName(e) == shell.T("achProgressName",hiddenTitle,0)),"locked hidden progress indicator uses masked accessible name");
                need(LogicalAll<FrameworkElement>(host).Any(e => AutomationProperties.GetName(e) == shell.T("achProgressName",hiddenTitle,50)),"in-progress hidden progress indicator uses masked accessible name");
                need(LogicalAll<FrameworkElement>(host).Any(e => AutomationProperties.GetName(e) == shell.T("achProgressName","SECRET REVEALED TITLE",100)),"completed hidden progress indicator uses revealed accessible name");
                need(LogicalAll<FrameworkElement>(host).Any(e => AutomationProperties.GetName(e) == shell.T("achProgressName",full.Items[1].DisplayName,40)),"visible in-progress progress indicator carries real percent");
                var heroProgress = LogicalAll<FrameworkElement>(host).Where(e => AutomationProperties.GetName(e) == shell.T("achSummary",3,7)).ToList();
                need(heroProgress.Count >= 1 && AutomationProperties.GetHelpText(heroProgress[0]) == shell.T("achSummary",3,7),"hero progress indicator has a real accessible summary");

                var filters = LogicalAll<RadioButton>(host).ToList();
                string allLabel = shell.T("achFilterCount",shell.T("achFilterAll"),"7");
                string progressLabel = shell.T("achFilterCount",shell.T("achFilterInProgress"),"2");
                string completedLabel = shell.T("achFilterCount",shell.T("achFilterCompleted"),"3");
                string lockedLabel = shell.T("achFilterCount",shell.T("achFilterLocked"),"2");
                need(filters.Count == 4 && filters.All(f => !String.IsNullOrEmpty(f.GroupName) && f.GroupName == filters[0].GroupName && f.Focusable && f.IsTabStop),
                    "four focusable filter options share one radio group");
                need(filters.Select(f => (string)f.Content).SequenceEqual(new[]{ allLabel,progressLabel,completedLabel,lockedLabel }),"filter labels carry derived counts in order");
                need(filters.All(f => AutomationProperties.GetName(f) == (string)f.Content),"filter options expose localized accessible names");
                need(LogicalAll<FrameworkElement>(host).Any(e => AutomationProperties.GetName(e) == shell.T("achFilterName")),"filter group has an accessible name");
                need(filters[0].IsChecked == true,"All filter is selected by default");
                filters[1].IsChecked = true; host.UpdateLayout();
                need(AchRows(host).Count == 2 && AchRows(host).All(r => ((AchievementsUiItem)((Plate)r).Tag).InProgress),"In progress filter shows only the 2 in-progress items");
                var progressSaid = AchAllStrings(host);
                foreach (string secret in lockedSecrets) need(!AchAnySays(progressSaid,secret),"filtered hidden spoiler leaks nowhere: " + secret);
                need(AchAnySays(progressSaid,hiddenTitle),"filtered in-progress hidden item still shows generic hidden title");
                filters[2].IsChecked = true; host.UpdateLayout();
                need(AchRows(host).Count == 3 && AchRows(host).All(r => ((AchievementsUiItem)((Plate)r).Tag).Completed),"Completed filter shows only the 3 completed items");
                need(AchAnySays(AchAllStrings(host),"SECRET REVEALED TITLE") && AchAnySays(AchAllStrings(host),"SECRET REVEALED DESCRIPTION"),"Completed filter reveals completed hidden item");
                filters[3].IsChecked = true; host.UpdateLayout();
                need(AchRows(host).Count == 2 && AchRows(host).All(r => ((AchievementsUiItem)((Plate)r).Tag).Locked),"Locked filter shows only the 2 unstarted items");
                filters[0].IsChecked = true; host.UpdateLayout();
                need(AchRows(host).Count == 7,"All filter restores all 7 items");

                Grid emptyHost;
                AchHost(shell,empty,new Size(853,485),out emptyHost);
                NeedFit(emptyHost,"empty snapshot page at 853 x 485",need);
                var emptyFilters = LogicalAll<RadioButton>(emptyHost).ToList();
                string emptyAll = shell.T("achFilterCount",shell.T("achFilterAll"),"7");
                string emptyProgress = shell.T("achFilterCount",shell.T("achFilterInProgress"),"0");
                string emptyCompleted = shell.T("achFilterCount",shell.T("achFilterCompleted"),"0");
                string emptyLocked = shell.T("achFilterCount",shell.T("achFilterLocked"),"7");
                need(emptyFilters.Count == 4 && emptyFilters.Select(f => (string)f.Content).SequenceEqual(new[]{ emptyAll,emptyProgress,emptyCompleted,emptyLocked }),
                    "empty snapshot filter labels carry real counts (0 completed, 0 in progress, 7 locked)");
                need(AchRows(emptyHost).Count == 7 && AchRows(emptyHost).All(r => ((AchievementsUiItem)((Plate)r).Tag).Locked),"empty snapshot shows 7 locked rows");
                var emptySaid = AchAllStrings(emptyHost);
                need(AchAnySays(emptySaid,shell.T("achSummary",0,7)) && AchAnySays(emptySaid,shell.T("achNoProgressNote")) && AchAnySays(emptySaid,shell.T("achStatusLocked")),
                    "empty snapshot shows 0 of 7, locked status and no-progress note");
                foreach (string secret in allSecrets) need(!AchAnySays(emptySaid,secret),"empty snapshot leaks no hidden item, even previously-revealed ones: " + secret);
                var emptyCompletedFilter = AchFilterRadio(emptyHost,emptyCompleted);
                need(emptyCompletedFilter != null,"Completed filter exists in empty snapshot");
                emptyCompletedFilter.IsChecked = true; emptyHost.UpdateLayout();
                need(AchRows(emptyHost).Count == 0 && AchAnySays(AchAllStrings(emptyHost),shell.T("achFilterEmpty"))
                    && AchAnySays(AchAllStrings(emptyHost),shell.T("achSummary",0,7)),
                    "empty Completed filter explains itself with localized copy and keeps honest 0 of 7 summary");
                need(AchFilterRadio(emptyHost,emptyAll).IsChecked != true,"selecting Completed changes the active filter");
                AchFilterRadio(emptyHost,emptyAll).IsChecked = true; emptyHost.UpdateLayout();
                need(AchRows(emptyHost).Count == 7 && AchFilterRadio(emptyHost,emptyAll).IsChecked == true,"All filter restores 7 locked rows");

                Grid noCatalogHost;
                AchHost(shell,missingCatalog,new Size(853,485),out noCatalogHost);
                NeedFit(noCatalogHost,"empty catalog page at 853 x 485",need);
                var noneSaid = AchAllStrings(noCatalogHost);
                need(AchRows(noCatalogHost).Count == 0 && !LogicalAll<RadioButton>(noCatalogHost).Any(),"empty catalog shows no rows or filters");
                need(AchAnySays(noneSaid,shell.T("achEmptyTitle")) && AchAnySays(noneSaid,shell.T("achEmptyBody"))
                    && !AchAnySays(noneSaid,english.T("achSummary",0,0)) && !AchAnySays(noneSaid,"%"),
                    "empty catalog shows honest localized empty state with no counts or progress");

                Grid warnHost;
                AchHost(shell,mismatch,new Size(853,485),out warnHost);
                NeedFit(warnHost,"mismatch warning page at 853 x 485",need);
                var warnSaid = AchAllStrings(warnHost);
                need(AchAnySays(warnSaid,shell.T("achDataWarning")) && AchAnySays(warnSaid,shell.T("achNoProgressNote")),"mismatch snapshot shows localized data warning and no-progress note");
                need(AchRows(warnHost).Count == 7 && AchRows(warnHost).All(r => ((AchievementsUiItem)((Plate)r).Tag).Locked),"mismatch snapshot renders only locked catalog rows");
                foreach (string secret in allSecrets) need(!AchAnySays(warnSaid,secret),"mismatch snapshot leaks no spoiler: " + secret);

                Grid invalidHost;
                AchHost(shell,invalidCatalog,new Size(853,485),out invalidHost);
                NeedFit(invalidHost,"invalid catalog page at 853 x 485",need);
                var invalidSaid = AchAllStrings(invalidHost);
                need(AchAnySays(invalidSaid,shell.T("achDataWarning")) && AchAnySays(invalidSaid,shell.T("achEmptyTitle")) && AchRows(invalidHost).Count == 0,
                    "invalid catalog shows data warning plus honest empty state");
            } finally { shell.Close(); }

            // 4. Light theme reference size.
            var lightPrefs = new Preferences { onboarded = true, language = "en", theme = "light" };
            var lightShell = new Shell(root,lightPrefs,true);
            try {
                Grid lightHost;
                AchHost(lightShell,AchievementsUiModel.Build(catalog,snapshot,lightShell.locale,now),new Size(960,620),out lightHost);
                need(!lightShell.dark,"light preview shell resolves the light theme");
                NeedFit(lightHost,"light theme achievements page at 960 x 620",need);
                need(AchRows(lightHost).Count == 7 && AchAnySays(AchAllStrings(lightHost),lightShell.T("achSummary",3,7)),"light theme renders the same synthetic page");
            } finally { lightShell.Close(); }

            // 5. Every active locale builds and fits the full synthetic page at both reference sizes.
            foreach (string code in Locale.Codes) {
                var lp = new Preferences { onboarded = true, language = code, theme = "dark" };
                var ls = new Shell(root,lp,true);
                try {
                    need(ls.locale.Code == code,code + ": locale resolves to itself");
                    var lmodel = AchievementsUiModel.Build(catalog,snapshot,ls.locale,now);
                    string dateLine = ls.T("achUnlockedOn",ls.locale.Day(new DateTime(2026,12,20,18,30,0,DateTimeKind.Utc).ToLocalTime(),now));
                    string progressFilter = ls.T("achFilterCount",ls.T("achFilterInProgress"),"2");
                    foreach (var size in new[]{ new Size(960,620), new Size(853,485) }) {
                        Grid lhost;
                        AchHost(ls,lmodel,size,out lhost);
                        NeedFit(lhost,code + ": achievements page at " + size.Width + " x " + size.Height,need);
                        var visible = AchAllStrings(lhost);
                        need(AchRows(lhost).Count == 7 && AchAnySays(visible,ls.T("achSummary",3,7)),code + ": localized page built at " + size.Width + " x " + size.Height);
                        need(AchAnySays(visible,dateLine) && AchAnySays(visible,ls.T("achDateUnknown")),code + ": known and unknown unlock date copy localized");
                        need(AchAnySays(visible,ls.T("achHiddenTitle")) && AchAnySays(visible,ls.T("achHiddenDescription")),code + ": hidden generic copy localized");
                        need(AchFilterRadio(lhost,progressFilter) != null,code + ": filter counts localized");
                        foreach (string token in new[]{ "{0}","{1}","{2}" }) need(!AchAnySays(visible,token),code + ": no unresolved placeholder visible (" + token + ")");
                        foreach (string secret in lockedSecrets) need(!AchAnySays(visible,secret),code + ": hidden spoilers stay masked (" + secret + ")");
                        need(!AchAnySays(visible,"Coroq") && !AchAnySays(visible,"Darner"),code + ": page names no excluded product");
                    }
                } finally { ls.Close(); }
            }

            // 6. Gate semantics: production exact "1" baseline; isolated beta defaults on with explicit
            // opt-out; no standalone footer page/nav; unsupported games never get the details tab.
            try {
                string[] offValues = { null,"","0","true","TRUE","True","yes","on"," 1","1 ","01","10","2" };
                foreach (string value in offValues) {
                    need(!AchievementsUiHost.GateFor(false,value,false),"production gate is off for non-exact value '" + (value ?? "<null>") + "'");
                }
                need(AchievementsUiHost.GateFor(false,"1",false),"production gate is on only for exact value \"1\"");
                need(AchievementsUiHost.GateFor(true,null,false),"beta build defaults on when env is absent and user has not opted out");
                need(!AchievementsUiHost.GateFor(true,null,true),"beta build explicit user opt-out turns the gate off");
                need(!AchievementsUiHost.GateFor(true,"0",false),"beta explicit env 0 turns the gate off");
                need(AchievementsUiHost.GateFor(true,"1",true),"beta explicit dev env 1 still forces the gate on");
                need(!AchievementsUiHost.GateFor(true,"yes",false) && !AchievementsUiHost.GateFor(true,"true",false),"beta non-exact explicit env values stay off");

                Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"0");
                need(!AchievementsUiHost.GateOn && !AchievementsUiHost.Enabled(new Preferences()),"env 0 is an explicit opt-out for both bare and prefs gate");
                Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
                need(AchievementsUiHost.GateOn,"gate on for exact \"1\"");
                Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,null);
                need(AchievementsUiHost.Enabled(new Preferences { achievementsOff = true }) == false,"persisted user opt-out disables the gate");
                need(AchievementsUiHost.Enabled(new Preferences { achievementsOff = false }) == AchievementsUiHost.GateOn,"default prefs follow build default when env is absent");
                need(AchievementsUiHost.NoticesEnabled(new Preferences { achievementNoticesOff = true }) == false,"persisted notices opt-out disables notices");

                int offCatalogCalls = 0, offSnapshotCalls = 0;
                Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"0");
                AchievementsUiHost.ClearProviders();
                AchievementsUiHost.CatalogProvider = delegate { offCatalogCalls++; return catalog; };
                AchievementsUiHost.SnapshotProvider = delegate { offSnapshotCalls++; return snapshot; };
                var offPrefs = new Preferences { onboarded = true, language = "en", theme = "dark" };
                var offShell = new Shell(root,offPrefs,true);
                try {
                    need(!offShell.navigation.ContainsKey("achievements"),"standalone Achievements footer nav is gone when gate is off");
                    need(offShell.navigation.ContainsKey("library") && offShell.navigation.ContainsKey("news") && offShell.navigation.ContainsKey("help")
                        && offShell.navigation.ContainsKey("settings") && offShell.navigation.ContainsKey("shaders"),"gate off keeps the existing rail entries");
                    var beforePage = offShell.stage.Child;
                    offShell.lastPageFailure = null;
                    offShell.Go("achievements");
                    need(offShell.page == "library" && ReferenceEquals(offShell.stage.Child,beforePage) && offShell.lastPageFailure == null
                        && offCatalogCalls == 0 && offSnapshotCalls == 0,"standalone Go(achievements) is gone without providers or page change");
                    offShell.page = "achievements";
                    offShell.lastPageFailure = null;
                    offShell.RenderPage(false);
                    need(offShell.page == "library" && offShell.lastPageFailure == null && offCatalogCalls == 0 && offSnapshotCalls == 0,
                        "legacy direct achievements page render redirects to library without providers");
                    offShell.page = "achievements";
                    offShell.lastPageFailure = null;
                    offShell.LayPage(new Size(960,620));
                    need(offShell.page == "library" && offShell.lastPageFailure == null && offCatalogCalls == 0 && offSnapshotCalls == 0,
                        "legacy redraw redirects a stale achievements page without providers");
                } finally { offShell.Close(); }

                Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
                int catalogCalls = 0, snapshotCalls = 0;
                AchievementsUiHost.CatalogProvider = delegate { catalogCalls++; return catalog; };
                AchievementsUiHost.SnapshotProvider = delegate { snapshotCalls++; return snapshot; };
                var onPrefs = new Preferences { onboarded = true, language = "en", theme = "dark" };
                var onShell = new Shell(root,onPrefs,true);
                try {
                    need(!onShell.navigation.ContainsKey("achievements"),"standalone Achievements footer nav is gone even when gate is on");
                    need(!onShell.navigation.ContainsKey("achievements") && onShell.navigation.ContainsKey("library") && onShell.navigation.ContainsKey("news")
                        && onShell.navigation.ContainsKey("help") && onShell.navigation.ContainsKey("settings") && onShell.navigation.ContainsKey("shaders"),
                        "gate on keeps the existing rail entries without a standalone Achievements item");
                    onShell.Go("achievements");
                    need(onShell.page == "library" && catalogCalls == 0 && snapshotCalls == 0,"standalone Go(achievements) never opens a page or calls providers");
                    onShell.page = "achievements";
                    onShell.lastPageFailure = null;
                    onShell.RenderPage(false);
                    need(onShell.page == "library" && onShell.lastPageFailure == null && catalogCalls == 0 && snapshotCalls == 0,
                        "stale achievements page render redirects to library even when gate is on");
                    var synthetic = onShell.prefs.library[0];
                    onShell.Go("details",synthetic);
                    need(onShell.page == "details" && onShell.detailsTab == "overview","synthetic unsupported game opens overview");
                    var tabs = LogicalAll<RadioButton>(onShell.detailsSwitch).ToList();
                    need(tabs.Select(t => t.Content as string).SequenceEqual(new[]{ onShell.T("gameOverview"),onShell.T("gameSettings"),onShell.T("gameTabPerformance"),onShell.T("gameTabSaves"),onShell.T("gameTabMods") }),
                        "unsupported game keeps the five existing details tabs");
                    need(!tabs.Any(t => t.Content as string == onShell.T("achTitle")),"unsupported game has no Achievements tab");
                    onShell.OpenTab(synthetic,"achievements");
                    need(onShell.detailsTab == "overview" && catalogCalls == 0 && snapshotCalls == 0,"OpenTab achievements on unsupported game is refused without providers");
                } finally { onShell.Close(); }
                AchievementsUiHost.ClearProviders();
            } finally {
                Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,savedGate);
                AchievementsUiHost.CatalogProvider = savedCatalog;
                AchievementsUiHost.SnapshotProvider = savedSnapshot;
            }

            // 7. Optional clearly-labeled synthetic preview artifact.
            string preview = Environment.GetEnvironmentVariable("COROQ_ACHIEVEMENTS_PREVIEW_DIR");
            if (!String.IsNullOrWhiteSpace(preview) && Path.IsPathRooted(preview)) AchievementsUiWritePreview(root,preview);
            Console.WriteLine("achievementsUi: synthetic catalog/page only; " + AchievementsUiModel.Keys.Length + " new locale keys with placeholder parity across "
                + InterfaceLanguages.Bundled.Length + " bundled locales; " + Locale.Codes.Length + " active locales fit at 960x620 and 853x485; empty/no-progress/full snapshot, hidden masks in text/automation/tooltip, completed reveal, strict ISO dates with unknown vs known, filters/counts/empty-filter; gate production exact-1/beta default+opt-out; standalone footer nav/page removed; unsupported games keep five tabs and no providers verified; "
                + (String.IsNullOrWhiteSpace(preview) ? "no preview requested" : "synthetic preview written to " + preview));
        } finally {
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,savedGate);
            AchievementsUiHost.CatalogProvider = savedCatalog;
            AchievementsUiHost.SnapshotProvider = savedSnapshot;
            Motion.Still = still;
            RenderOptions.ProcessRenderMode = rendering;
            try { if (Directory.Exists(root)) Directory.Delete(root,true); } catch (IOException) {} catch (UnauthorizedAccessException) {}
        }
    }
}
}
