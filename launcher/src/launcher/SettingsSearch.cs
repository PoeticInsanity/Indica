// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;

namespace Coroq {
internal sealed partial class Shell {
    string PlaceWords(MenuPart part) {
        return String.Join(" / ",new[]{M(part.Page.Label)}.Concat(MenuMap.Path(part).Where(p => p.Label != null).Select(p => M(p.Label))));
    }
    IEnumerable<FrameworkElement> FoundHosts() { return pane.List.Children.OfType<StackPanel>().SelectMany(p => p.Children.OfType<FrameworkElement>()); }

    List<string> WordsOf(SettingRow row,MenuPart part) {
        var texts = SearchTexts(row.Name,row.Help,row.Id);
        texts.Add(row.Label);
        texts.AddRange(MenuMap.KeysOf(row.Id)); texts.Add(row.Id);
        var keys = MenuMap.KeysOf(row.Id);
        for (int dot = row.Id.LastIndexOf('.'); dot > 0; dot = row.Id.LastIndexOf('.',dot - 1)) keys.Add(row.Id.Substring(0,dot));
        foreach (string id in keys.Where(k => k != row.Id).SelectMany(k => new[]{"search." + k,"search.menu." + k,"menu." + k,"panel." + k})) { texts.Add(GameMenu.Text(locale.Code,id)); texts.Add(GameMenu.Text("en",id)); }
        texts.AddRange(row.Labels.Where(l => !String.IsNullOrEmpty(l)));
        if (row.Kind == RowKind.Act && row.HiddenBy == null) texts.Add(row.Other);
        if (row.Flag != null) texts.Add(row.Flag);
        foreach (var at in MenuMap.Path(part).Where(p => p.Label != null)) { texts.Add(M(at.Label)); texts.Add(GameMenu.Text("en",at.Label)); }
        var s = SwitchKeys.Find(row.Id);
        if (s != null) texts.Add(s.Env);
        return texts.Where(t => !String.IsNullOrEmpty(t)).ToList();
    }
    List<KeyValuePair<SettingRow,MenuPart>> FoundSettings(string query,RowsNow n) {
        var first = new List<KeyValuePair<SettingRow,MenuPart>>(); var after = new List<KeyValuePair<SettingRow,MenuPart>>(); var hidden = new List<KeyValuePair<SettingRow,MenuPart>>();
        foreach (var part in MenuMap.Pages.SelectMany(p => p.Parts)) {
            var rows = new List<SettingRow>();
            foreach (string id in MenuMap.RowsOf(part)) AddModel(rows,id,n);
            var gone = MenuMap.RowsOf(part).Where(id => MenuMap.Needs.ContainsKey(id) && rows.All(r => r.Id != id)).Select(id => HiddenRow(id,n)).Where(r => r != null).ToList();
            foreach (var row in rows.Concat(gone)) {
                if (!SearchMatches(query,WordsOf(row,part))) continue;
                (row.HiddenBy != null ? hidden : SearchMatches(query,new[]{row.Label}) ? first : after).Add(new KeyValuePair<SettingRow,MenuPart>(row,part));
            }
        }
        return first.Concat(after).Concat(hidden).ToList();
    }
    void FillFound() {
        var found = FoundSettings(settingsQuery,pane.Now);
        pane.Found.Clear();
        foreach (var hit in found) pane.Found[hit.Key.Id] = hit.Value;
        var rows = pane.List.Children.OfType<StackPanel>().FirstOrDefault();
        if (rows == null || pane.List.Children.Count != 1) { pane.List.Children.Clear(); pane.Rows.Clear(); pane.List.Children.Add(rows = new StackPanel()); }
        if (found.Count == 0) {
            rows.Children.Clear(); pane.Rows.Clear();
            pane.List.Children.Add(Nothing(T("search.none")));
            return;
        }
        var places = found.ToDictionary(f => f.Key.Id,f => f.Key.HiddenBy == null ? PlaceWords(f.Value) : f.Key.Notes[0]);
        PlaceRows(rows,found.Select(f => f.Key).ToList(),id => places[id]);
        foreach (string gone in pane.Rows.Keys.Where(id => !pane.Found.ContainsKey(id)).ToList()) pane.Rows.Remove(gone);
    }
    void LeadsHome(ShownRow row) {
        var note = row.View.Note;
        string id = row.Now.HiddenBy ?? row.Id;
        note.Cursor = Cursors.Hand; note.Background = System.Windows.Media.Brushes.Transparent; note.HorizontalAlignment = HorizontalAlignment.Left;
        note.MouseEnter += delegate { note.TextDecorations = TextDecorations.Underline; };
        note.MouseLeave += delegate { note.TextDecorations = null; };
        note.MouseLeftButtonUp += (s,e) => { e.Handled = true; Guard(delegate { ShowSetting(pane.Game,id); }); };
    }
    int SearchSettings() {
        if (pane == null) return 0;
        bool typed = settingsSearch != null && settingsSearch.IsKeyboardFocusWithin;
        settingPicked = null; LetKeyGo();
        if (settingsQuery.Length == 0) { ShowSettings(); BackTo(pane.Scroll,SettingsPlace(pane.Game)); }
        else {
            if (pane.Parts.Count > 0) { pane.Parts.Clear(); pane.Rows.Clear(); pane.List.Children.Clear(); MarkPages(); }
            FillSettings();
            pane.Scroll.ScrollToTop();
        }
        if (typed && !settingsSearch.IsKeyboardFocusWithin) settingsSearch.Focus();
        return pane.Found.Count;
    }
    void SearchToFirst(object sender,KeyEventArgs e) {
        if (e.Key != Key.Enter && e.Key != Key.Down || FieldMenu.Holds(e)) return;
        var stops = SettingStops();
        if (stops.Count == 0) return;
        e.Handled = FocusStop(stops[0]);
    }
}
}
