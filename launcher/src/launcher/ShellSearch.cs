// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;

namespace Coroq {
internal sealed partial class Shell {
    sealed class SearchRow {
        internal FrameworkElement Row; internal Panel Card; internal string Caption; internal List<string> Texts;
    }
    sealed class SearchGroup { internal FrameworkElement Head; internal Panel Panel; internal List<SearchRow> Rows; }
    string settingsQuery = "";
    TextBox settingsSearch;
    TextBlock searchCount, searchHint, searchNone;
    FrameworkElement settingsTabs;
    List<SearchGroup> searchGroups;
    List<SearchRow> searchRows;
    string searchKeyNext;
    bool padLast, padSending;

    internal static string Fold(string text) {
        if (String.IsNullOrEmpty(text)) return "";
        var plain = new StringBuilder();
        foreach (char c in text.Normalize(NormalizationForm.FormD))
            if (CharUnicodeInfo.GetUnicodeCategory(c) != UnicodeCategory.NonSpacingMark) plain.Append(c);
        return plain.ToString().Normalize(NormalizationForm.FormC).ToLowerInvariant();
    }
    static readonly Regex NotWord = new Regex(@"[^\p{L}\p{Nd}]+",RegexOptions.Compiled);
    internal static bool SearchMatches(string query,IEnumerable<string> texts) {
        var asked = NotWord.Split(Fold(query)).Where(w => w.Length > 0).ToList();
        if (asked.Count == 0) return true;
        var words = new List<string>();
        foreach (var t in texts ?? new string[0]) words.AddRange(NotWord.Split(Fold(t)).Where(w => w.Length > 0));
        return asked.All(q => words.Any(w => w.StartsWith(q,StringComparison.Ordinal)));
    }
    internal static bool OpensSearch(bool ctrl,Key key,string typed,bool inTextField) {
        return (ctrl && key == Key.F) || (typed == "/" && !inTextField);
    }
    internal string SearchHintFor(bool pad,bool typing) { return !typing ? "" : pad ? "Ⓑ" : T("search.escHint"); }

    static Locale englishLocale;
    static Locale English { get { return englishLocale ?? (englishLocale = new Locale("en","en")); } }
    Dictionary<string,string> textKeys, menuTextKeys;
    string textKeysOf;
    static string Get(Dictionary<string,string> table,string key) { string v; return key != null && table != null && table.TryGetValue(key,out v) ? v : null; }
    string KeyOf(string text,bool menu) {
        if (String.IsNullOrEmpty(text)) return null;
        if (textKeys == null || textKeysOf != locale.Code) {
            textKeysOf = locale.Code;
            textKeys = new Dictionary<string,string>();
            foreach (var pair in locale.Strings) if (!textKeys.ContainsKey(pair.Value)) textKeys[pair.Value] = pair.Key;
            menuTextKeys = new Dictionary<string,string>();
            foreach (var pair in GameMenu.Texts(locale.Code)) if (!menuTextKeys.ContainsKey(pair.Value)) menuTextKeys[pair.Value] = pair.Key;
        }
        string key; return (menu ? menuTextKeys : textKeys).TryGetValue(text,out key) ? key : null;
    }
    List<string> SearchTexts(string caption,string detail,string setting) {
        var texts = new List<string> { caption, detail };
        var en = English.Strings;
        string key = KeyOf(caption,false), help = KeyOf(detail,false);
        if (key != null) { texts.Add(Get(en,key)); texts.Add(Get(locale.Strings,"search." + key)); texts.Add(Get(en,"search." + key)); }
        if (help != null) texts.Add(Get(en,help));
        var menuMine = GameMenu.Texts(locale.Code); var menuEn = GameMenu.Texts("en");
        string mkey = KeyOf(caption,true), mhelp = KeyOf(detail,true);
        if (mkey != null) texts.Add(Get(menuEn,mkey));
        if (mhelp != null) texts.Add(Get(menuEn,mhelp));
        if (setting == null && mkey != null) {
            var m = Regex.Match(mkey,@"^title\.([a-z0-9_]+)\.label$");
            setting = m.Success ? m.Groups[1].Value : mkey;
        }
        if (setting != null) {
            var s = GameMenu.Settings.FirstOrDefault(x => x.Key == setting);
            if (s != null) { texts.Add(GameMenu.Label(s,"en",false)); texts.Add(s.About); }
            foreach (var k in new[]{ "search." + setting, mkey == null ? null : "search." + mkey }) { if (k == null) continue; texts.Add(Get(menuMine,k)); texts.Add(Get(menuEn,k)); }
        }
        return texts.Where(t => !String.IsNullOrEmpty(t)).ToList();
    }
    void RegisterSearchRow(Panel card,FrameworkElement row,string caption,string detail,TextBlock name = null) {
        string setting = searchKeyNext; searchKeyNext = null;
        if (searchRows != null) searchRows.Add(new SearchRow { Row = row, Card = card, Caption = caption, Texts = SearchTexts(caption,detail,setting) });
    }

    bool SearchablePage { get { return page == "settings" || (page == "details" && detailsTab == "settings"); } }
    UIElement SettingsSearchBar() {
        var bar = new DockPanel { LastChildFill = false, Margin = new Thickness(0,16,0,0) };
        settingsSearch = new TextBox { Style = BareField(), Tag = T("search.title"), Text = settingsQuery, VerticalAlignment = VerticalAlignment.Center };
        AutomationProperties.SetName(settingsSearch,T("search.title"));
        settingsSearch.TextChanged += delegate { Guard(delegate { SearchChanged(settingsSearch.Text); }); };
        settingsSearch.GotKeyboardFocus += delegate { UpdateSearchHint(); };
        settingsSearch.LostKeyboardFocus += delegate { UpdateSearchHint(); };
        var frame = new Border { CornerRadius = Theme.Round("field"), Width = 340, MinHeight = Tokens.Number("control.field"), Background = P("Field"), BorderBrush = P("Edge"), BorderThickness = new Thickness(1) };
        var dock = new DockPanel { Margin = new Thickness(12,0,12,0) };
        var icon = Glyph(Icons.Of("search"),16,P("Muted")); icon.Margin = new Thickness(0,0,10,0); icon.VerticalAlignment = VerticalAlignment.Center;
        DockPanel.SetDock(icon,Dock.Left); dock.Children.Add(icon);
        dock.Children.Add(settingsSearch);
        frame.Child = dock;
        var box = settingsSearch;
        box.GotKeyboardFocus += delegate { frame.BorderBrush = P("Focus"); };
        box.LostKeyboardFocus += delegate { frame.BorderBrush = P("Edge"); };
        bar.Children.Add(frame);
        searchCount = Text("",13,P("Muted"),600); searchCount.Margin = new Thickness(12,0,0,0); searchCount.VerticalAlignment = VerticalAlignment.Center;
        bar.Children.Add(searchCount);
        searchHint = Text("",13,P("Faint")); searchHint.Margin = new Thickness(12,0,0,0); searchHint.VerticalAlignment = VerticalAlignment.Center;
        bar.Children.Add(searchHint);
        UpdateSearchHint();
        return bar;
    }
    void UpdateSearchHint() {
        if (searchHint == null || settingsSearch == null) return;
        searchHint.Text = SearchHintFor(padLast,settingsSearch.IsKeyboardFocused && settingsSearch.Text.Length > 0);
    }
    void OpenSettingsSearch(bool fromPad) {
        if (!SearchablePage || settingsSearch == null) return;
        padLast = fromPad;
        settingsSearch.Focus(); settingsSearch.SelectAll();
        if (fromPad && !demo) {
            try {
                string tip = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.CommonProgramFiles),"microsoft shared","ink","TabTip.exe");
                if (File.Exists(tip)) Process.Start(new ProcessStartInfo(tip) { UseShellExecute = true });
            } catch (Exception e) { if (!(e is System.ComponentModel.Win32Exception || e is InvalidOperationException)) throw; }
        }
        UpdateSearchHint();
    }
    internal string SearchEscape() {
        if (settingsSearch != null && settingsSearch.Text.Length > 0) { settingsSearch.Text = ""; UpdateSearchHint(); return "cleared"; }
        if (stage != null) Keyboard.Focus(stage);
        UpdateSearchHint();
        return "closed";
    }
    void SearchChanged(string text) {
        string before = settingsQuery;
        settingsQuery = (text ?? "").Trim();
        if (settingsTabs != null) settingsTabs.Visibility = settingsQuery.Length > 0 ? Visibility.Collapsed : Visibility.Visible;
        if (settingsQuery.Length == 0) {
            searchGroups = null;
            if (before.Length > 0 && sectionHost != null) sectionHost.Child = Section();
            if (searchCount != null) searchCount.Text = "";
        } else if (searchGroups == null || before.Length == 0) { if (sectionHost != null) sectionHost.Child = Section(); }
        else ApplySettingsSearch();
        UpdateSearchHint();
    }

    List<KeyValuePair<string,Action<Panel>>> SearchSources() {
        var list = new List<KeyValuePair<string,Action<Panel>>>();
        foreach (var s in Sections()) {
            if (s == "about") continue;
            string one = s;
            list.Add(new KeyValuePair<string,Action<Panel>>(T("section_" + one),p => BuildSection(one,p)));
        }
        return list;
    }
    FrameworkElement SearchView() {
        var view = new StackPanel();
        searchNone = Text(T("search.none"),14,P("Muted")); searchNone.Margin = new Thickness(2,4,0,12);
        view.Children.Add(searchNone);
        searchGroups = new List<SearchGroup>();
        string kept = section;
        try {
            foreach (var source in SearchSources()) {
                var panel = new Columns();
                searchRows = new List<SearchRow>();
                source.Value(panel);
                var head = Heading(source.Key,SectionTitleSize,P("Ink")); head.Margin = new Thickness(2,8,0,12);
                view.Children.Add(head); view.Children.Add(panel);
                searchGroups.Add(new SearchGroup { Head = head, Panel = panel, Rows = searchRows });
            }
        } finally { searchRows = null; searchKeyNext = null; section = kept; }
        ApplySettingsSearch();
        return view;
    }
    static FrameworkElement TopOf(DependencyObject e,DependencyObject root) {
        while (e != null) {
            var up = LogicalTreeHelper.GetParent(e) ?? System.Windows.Media.VisualTreeHelper.GetParent(e);
            if (up == root) return e as FrameworkElement;
            e = up;
        }
        return null;
    }
    internal int ApplySettingsSearch() {
        if (page == "details") return SearchSettings();
        int found = 0;
        if (searchGroups == null) return 0;
        foreach (var group in searchGroups) {
            int hits = 0;
            var shown = new HashSet<FrameworkElement>();
            var rows = new HashSet<FrameworkElement>(group.Rows.Select(r => r.Row));
            foreach (var card in group.Rows.Select(r => r.Card).Distinct())
                foreach (UIElement child in card.Children) if (!rows.Contains(child as FrameworkElement)) child.Visibility = Visibility.Collapsed;
            foreach (var row in group.Rows) {
                bool hit = SearchMatches(settingsQuery,row.Texts);
                row.Row.Visibility = hit ? Visibility.Visible : Visibility.Collapsed;
                if (!hit) continue;
                hits++;
                var top = TopOf(row.Card,group.Panel);
                if (top != null) shown.Add(top);
            }
            foreach (UIElement child in group.Panel.Children) child.Visibility = shown.Contains(child as FrameworkElement) ? Visibility.Visible : Visibility.Collapsed;
            group.Head.Visibility = group.Panel.Visibility = hits > 0 ? Visibility.Visible : Visibility.Collapsed;
            found += hits;
        }
        if (searchCount != null) searchCount.Text = found > 0 ? found.ToString(locale.Culture) : "";
        if (searchNone != null) searchNone.Visibility = found == 0 ? Visibility.Visible : Visibility.Collapsed;
        return found;
    }
    internal List<string> SearchFound() {
        if (page == "details") return pane.Found.Keys.Select(id => pane.Rows[id].Now.Label).ToList();
        return searchGroups == null ? new List<string>() : searchGroups.SelectMany(g => g.Rows).Where(r => r.Row.Visibility == Visibility.Visible).Select(r => r.Caption).ToList();
    }

    static Style bareField;
    static Style BareField() {
        return bareField ?? (bareField = (Style)System.Windows.Markup.XamlReader.Parse(
            "<Style xmlns='http://schemas.microsoft.com/winfx/2006/xaml/presentation' xmlns:x='http://schemas.microsoft.com/winfx/2006/xaml' TargetType='TextBox'>" +
            "<Setter Property='FocusVisualStyle' Value='{x:Null}'/><Setter Property='Foreground' Value='{DynamicResource Ink}'/>" +
            "<Setter Property='CaretBrush' Value='{DynamicResource Ink}'/><Setter Property='SelectionBrush' Value='{DynamicResource AccentLine}'/>" +
            "<Setter Property='FontSize' Value='14'/><Setter Property='Template'><Setter.Value><ControlTemplate TargetType='TextBox'><Grid Background='Transparent'>" +
            "<TextBlock x:Name='Hint' Text='{TemplateBinding Tag}' Foreground='{DynamicResource Faint}' VerticalAlignment='Center' Margin='2,0,0,0'" +
            " IsHitTestVisible='False' Visibility='Collapsed' TextTrimming='CharacterEllipsis'/>" +
            "<ScrollViewer x:Name='PART_ContentHost' VerticalAlignment='Center' Focusable='False' HorizontalScrollBarVisibility='Hidden' VerticalScrollBarVisibility='Hidden'/>" +
            "</Grid><ControlTemplate.Triggers><Trigger Property='Text' Value=''><Setter TargetName='Hint' Property='Visibility' Value='Visible'/></Trigger>" +
            "</ControlTemplate.Triggers></ControlTemplate></Setter.Value></Setter></Style>"));
    }
    void ShowFound(TextBlock name,string caption,string query) {
        var marks = FoundLetters(caption,query);
        if (marks == null) { name.Text = caption; return; }
        name.Inlines.Clear();
        int at = 0;
        while (at < caption.Length) {
            int end = at;
            while (end < caption.Length && marks[end] == marks[at]) end++;
            var run = new System.Windows.Documents.Run(caption.Substring(at,end - at));
            if (marks[at]) run.Foreground = P("AccentLine");
            name.Inlines.Add(run);
            at = end;
        }
    }
    internal static bool[] FoundLetters(string text,string query) {
        if (String.IsNullOrEmpty(text)) return null;
        string folded = Fold(text);
        if (folded.Length != text.Length) return null;
        var marks = new bool[text.Length];
        bool any = false;
        foreach (string w in NotWord.Split(Fold(query)).Where(x => x.Length > 0))
            for (int i = 0; i + w.Length <= folded.Length; i++) {
                bool start = i == 0 || !Char.IsLetterOrDigit(folded[i - 1]);
                if (!start || String.CompareOrdinal(folded,i,w,0,w.Length) != 0) continue;
                for (int k = 0; k < w.Length; k++) marks[i + k] = true;
                any = true;
            }
        return any ? marks : null;
    }
}
}
