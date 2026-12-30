// Copyright (C) 2026 the Coroq contributors and Indica contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Media;

namespace Coroq {
// Achievements page body. The caller owns the development gate, navigation and loading the snapshot/catalog
// data. The page never reads files, starts processes or talks to the network.
internal sealed partial class Shell {
    AchievementsUiModel achievementsModel;
    int achievementsFilterIndex;
    StackPanel achievementsListHost;

    // Ready for wiring in RenderPage/Tab: pass the model built from the
    // catalog + snapshot and the per-game scroll key.
    internal FrameworkElement AchievementsPage(AchievementsUiModel model,string scrollKey = null) {
        return TabView(scrollKey,AchievementsBody(model));
    }

    // Convenience entry points for integration: build with the shell's active locale and
    // local clock so unlock-date years are right, or pass an already-built model to
    // AchievementsBody for embedding inside an existing tab/page body.
    internal AchievementsUiModel AchievementsModelFor(IAchievementsUiCatalog catalog,IAchievementsUiSnapshot snapshot) {
        return AchievementsUiModel.Build(catalog,snapshot,locale,Now.ToLocalTime());
    }

    internal FrameworkElement AchievementsPageFor(IAchievementsUiCatalog catalog,IAchievementsUiSnapshot snapshot,string scrollKey = null) {
        return AchievementsPage(AchievementsModelFor(catalog,snapshot),scrollKey);
    }

    internal StackPanel AchievementsBody(AchievementsUiModel model) {
        achievementsModel = model ?? AchievementsUiModel.Build(null,null,locale,Now.ToLocalTime());
        achievementsFilterIndex = 0;
        achievementsListHost = null;
        var body = new StackPanel();
        body.Children.Add(AchievementsHero(achievementsModel));
        if (achievementsModel.DataWarning) body.Children.Add(Warning(achievementsModel.DataWarningText));
        if (achievementsModel.EmptyCatalog) {
            body.Children.Add(Nothing(achievementsModel.EmptyTitle,achievementsModel.EmptyBody));
            return body;
        }
        if (!achievementsModel.HasLocalProgress) body.Children.Add(Warning(achievementsModel.NoProgressNote,null,null,null,"Info"));
        var filters = AchievementsFilters(achievementsModel);
        if (filters != null) body.Children.Add(filters);
        achievementsListHost = new StackPanel();
        body.Children.Add(achievementsListHost);
        AchievementsFillList();
        return body;
    }

    FrameworkElement AchievementsHero(AchievementsUiModel model) {
        var content = new StackPanel();
        var stripe = new Border { Width = 4, Background = pal.AccentFill, CornerRadius = Theme.Round("bar"), Margin = new Thickness(0,2,14,2), VerticalAlignment = VerticalAlignment.Stretch };
        var words = new StackPanel();
        words.Children.Add(Headline(model.Title,PageTitleSize,32,P("Ink"),true));
        var note = Words(model.LocalNote,13.5,19,P("Muted"),400,true);
        note.Margin = new Thickness(0,4,0,0);
        words.Children.Add(note);
        var head = new DockPanel { LastChildFill = true };
        DockPanel.SetDock(stripe,Dock.Left);
        head.Children.Add(stripe);
        head.Children.Add(words);
        content.Children.Add(head);
        if (model.Total > 0) {
            var summary = Words(model.SummaryText,16,22,P("Ink"),600,true);
            summary.Margin = new Thickness(18,16,0,0);
            content.Children.Add(summary);
            ScaleTransform fill;
            var progress = Progress(model.CompletionFraction,out fill,6,new Thickness(18,10,0,2));
            AutomationProperties.SetName(progress,model.SummaryText);
            AutomationProperties.SetHelpText(progress,model.SummaryText);
            content.Children.Add(progress);
        }
        var plate = new Plate { Role = "pane", Fill = P("Pane"), Stroke = P("AccentEdge"), Padding = new Thickness(22,20,22,18), Margin = new Thickness(0,0,0,16), Child = content };
        AutomationProperties.SetName(plate,model.Total > 0 ? model.Title + ", " + model.SummaryText : model.Title);
        return plate;
    }

    FrameworkElement AchievementsFilters(AchievementsUiModel model) {
        if (model.Filters == null || model.Filters.Count == 0) return null;
        var labels = new string[model.Filters.Count];
        for (int i = 0; i < labels.Length; i++) {
            var filter = model.Filters[i];
            labels[i] = T("achFilterCount",AchievementsFilterName(filter),model.FilterCount(filter).ToString(locale.Culture));
        }
        if (achievementsFilterIndex < 0 || achievementsFilterIndex >= labels.Length) achievementsFilterIndex = 0;
        var pick = Segmented(T("achFilterName"),labels,achievementsFilterIndex,delegate(int index) {
            achievementsFilterIndex = index;
            if (achievementsListHost != null) AchievementsFillList();
        });
        var options = AchievementsDescendants<RadioButton>(pick).ToList();
        for (int i = 0; i < options.Count && i < labels.Length; i++) AutomationProperties.SetName(options[i],labels[i]);
        var row = new StackPanel();
        row.Children.Add(pick);
        row.Margin = new Thickness(0,0,0,14);
        return row;
    }

    static IEnumerable<T> AchievementsDescendants<T>(DependencyObject parent) where T : DependencyObject {
        if (parent == null) yield break;
        foreach (object child in LogicalTreeHelper.GetChildren(parent)) {
            var node = child as DependencyObject;
            if (node == null) continue;
            var found = node as T;
            if (found != null) yield return found;
            foreach (T nested in AchievementsDescendants<T>(node)) yield return nested;
        }
    }

    string AchievementsFilterName(AchievementsUiFilter filter) {
        if (filter == AchievementsUiFilter.InProgress) return T("achFilterInProgress");
        if (filter == AchievementsUiFilter.Completed) return T("achFilterCompleted");
        if (filter == AchievementsUiFilter.Locked) return T("achFilterLocked");
        return T("achFilterAll");
    }

    void AchievementsFillList() {
        if (achievementsListHost == null || achievementsModel == null) return;
        achievementsListHost.Children.Clear();
        var filter = achievementsFilterIndex >= 0 && achievementsFilterIndex < achievementsModel.Filters.Count
            ? achievementsModel.Filters[achievementsFilterIndex] : AchievementsUiFilter.All;
        var items = achievementsModel.Filtered(filter);
        if (items.Count == 0) {
            var none = Words(T("achFilterEmpty"),14,22,P("Muted"),400,true);
            var plate = new Plate { Role = "pane", Fill = P("Pane"), Stroke = P("PaneEdge"), Padding = new Thickness(20,18,20,18), Margin = new Thickness(0,0,0,12), Child = none };
            AutomationProperties.SetName(plate,T("achFilterEmpty"));
            achievementsListHost.Children.Add(plate);
            return;
        }
        foreach (var item in items) achievementsListHost.Children.Add(AchievementsRow(item));
    }

    FrameworkElement AchievementsRow(AchievementsUiItem item) {
        Brush tone = item.Completed ? P("Teal") : item.InProgress ? P("Accent") : P("Muted");
        var content = new StackPanel();
        var leading = new StackPanel { Orientation = Orientation.Horizontal };
        var mark = Theme.Dot(tone);
        mark.Margin = new Thickness(0,0,10,0);
        leading.Children.Add(mark);
        var title = Words(item.DisplayName,15.5,21,P("Ink"),600,true);
        leading.Children.Add(title);
        var figure = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Top };
        var percent = Words(item.PercentText,14,20,P("Ink"),600,false);
        percent.FontFamily = Mono;
        Typography.SetNumeralAlignment(percent,FontNumeralAlignment.Tabular);
        figure.Children.Add(percent);
        var status = Words(item.StatusText,12.5,19,tone,500,false);
        status.Margin = new Thickness(12,0,0,0);
        figure.Children.Add(status);
        content.Children.Add(new SideRow(leading,figure) { Below = 6 });
        if (!String.IsNullOrEmpty(item.DisplayDescription)) {
            var desc = Words(item.DisplayDescription,13.5,19,P("Muted"),400,true);
            desc.Margin = new Thickness(20,2,0,0);
            content.Children.Add(desc);
        }
        ScaleTransform fill;
        var bar = Progress(item.Percent / 100.0,out fill,4,new Thickness(20,10,0,0));
        AutomationProperties.SetName(bar,item.ProgressAutomationText);
        AutomationProperties.SetHelpText(bar,item.ProgressAutomationText);
        content.Children.Add(bar);
        if (item.HasUnlockedLine) {
            var when = Words(item.UnlockedText,12.5,18,item.DateKnown ? P("Teal") : P("Amber"),500,true);
            when.Margin = new Thickness(20,8,0,0);
            AutomationProperties.SetName(when,item.UnlockedText);
            content.Children.Add(when);
        }
        // Tooltip, help text and automation name all read only the already-masked fields, so a
        // hidden non-completed item exposes no original text through any presentation channel.
        var plate = new Plate { Role = "card", Fill = P("Pane"), Stroke = P("PaneEdge"), Padding = new Thickness(18,14,18,14), Margin = new Thickness(0,0,0,10), Child = content, Tag = item, Focusable = false };
        AutomationProperties.SetName(plate,item.AutomationText);
        AutomationProperties.SetHelpText(plate,item.DisplayDescription ?? "");
        AutomationProperties.SetItemStatus(plate,item.StatusText);
        plate.ToolTip = item.DisplayDescription ?? "";
        return plate;
    }
}
}
