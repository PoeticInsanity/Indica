// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    static readonly string[] RowsBelow = { "antivirus", "driverShaderCache" };
    void PcSection(Panel panel) {
        if (hardware == null) {
            var wait = Detecting(); wait.Margin = new Thickness(16,8,10,12);
            panel.Children.Add(wait);
            return;
        }
        Action changed = delegate { if (page == "settings" && section == "pc" && settingsQuery.Length == 0) KeepFocus(RefreshSection); };
        WhileShown(panel,delegate { ChecksChanged += changed; },delegate { ChecksChanged -= changed; });
        var checks = ChecksOf(null).Where(c => (c.Group == CheckGroup.Pc || c.Key == "commit") && !RowsBelow.Contains(c.Key)).ToList();
        var asking = Asking(checks);
        if (asking.Count > 0) {
            var first = RowGroup(panel);
            foreach (var c in asking) CheckEntry(first,c,null);
        }
        var facts = RowGroup(panel);
        foreach (var c in checks.Where(c => c.Key != AslrPolicy.Key && !asking.Contains(c))) {
            var card = c.Key == "gpu" && c.State == CheckState.Ok ? hardware.Preferred : null;
            string brand = card == null || card.name == null ? c.Brand : BrandMarks.HardwareBrand(card.name,card.vendor);
            FactLine(facts,c.Label,card == null || card.name == null ? c.Shown ?? c.Value : BrandMarks.Shown(card.name,brand),brand);
        }
        NvidiaGroup(panel);
        DefenderRow(RowGroup(panel));
    }
    internal static List<HardwareCheck> Asking(List<HardwareCheck> checks) {
        return checks.Where(c => c.State == CheckState.Fail).Concat(checks.Where(c => c.State == CheckState.Warn)).ToList();
    }
    RowView CheckEntry(Panel list,HardwareCheck c,GameEntry g) {
        string word = FixWord(c), said = c.Key == "antivirus" ? T("antivirusCost") : c.Value + (String.IsNullOrEmpty(c.Advice) ? "" : "\n" + Phrase(c.Advice));
        Button fix = null;
        if (word != null) {
            fix = RowButton(word,delegate { FixCheck(c,g); });
            AutomationProperties.SetName(fix,word + ", " + c.Label);
        }
        var row = SettingLine(list,c.Label,fix,said);
        row.Note.Foreground = P("Muted");
        var words = (StackPanel)row.Label.Parent; words.Margin = new Thickness(28,0,0,0);
        var mark = Icons.Draw(c.State == CheckState.Fail ? "circle-x" : "triangle-exclamation-point",16,P(c.State == CheckState.Fail ? "Danger" : "Amber"));
        mark.HorizontalAlignment = HorizontalAlignment.Left; mark.VerticalAlignment = VerticalAlignment.Top; mark.Margin = new Thickness(0,2,0,0);
        ((Grid)words.Parent).Children.Add(mark);
        AutomationProperties.SetName(row.Host,c.Label + ", " + said);
        if (!String.IsNullOrEmpty(c.Copy)) { var path = CopyLine(c.Copy); path.Margin = new Thickness(0,8,0,4); words.Children.Add(path); }
        return row;
    }

    void NvidiaGroup(Panel panel) {
        if (!NvidiaPc || (NvTool == null && !demo)) return;
        NvRebarSettle();
        var list = RowGroup(panel,T("nvGroup"));
        bool fine;
        string state = NvState(out fine);
        var keep = Switch(T("nvProfileKeep"),prefs.nvProfile,!working,NvKeep); WhilePlaying(keep);
        UIElement control = keep;
        if (prefs.nvProfile && !fine) {
            var now = RowButton(T("nvApplyNow"),delegate { NvChange("apply"); });
            now.IsEnabled = !working; WhilePlaying(now);
            control = Beside(now,control);
        }
        SettingLine(list,T("nvProfileKeep"),control,state);
        SettingLine(list,T("nvHeap"),Segmented(T("nvHeap"),new[]{T("automatic"),T("nvHeapGiB","1"),T("nvHeapGiB","2")},Array.IndexOf(NvHeap.Choices,NvHeap.Valid(prefs.nvHeap)),i => {
            prefs.nvHeap = NvHeap.Choices[i]; NvHeapSettle(); Persist();
            nvStatus = null; KeepFocus(RefreshSection);
        }),T("nvHeapHint"));
        string global = demo ? NvGlobalCache.Text(NvGlobalCache.Wanted) : nvGlobal;
        var cache = Switch(T("nvGlobalCache"),prefs.nvGlobalCache,!working,NvGlobalSwitch); WhilePlaying(cache);
        ulong? held;
        bool asSaid = prefs.nvGlobalCache && NvGlobalCache.TryValue(global,out held) && held == NvGlobalCache.Wanted;
        SettingLine(list,T("nvGlobalCache"),cache,global == null || asSaid ? null : T("nvGlobalNow",NvGlobalShown(global)));
        var repair = RowButton(T("nvRepair"),Repair);
        WhilePlaying(repair);
        nvRepairButton = repair;
        SettingLine(list,T("nvRepairRow"),repair,T("nvRepairHint"));
    }
    string NvState(out bool fine) {
        fine = false;
        if (nvStatus != null) return nvStatus;
        if (!prefs.nvProfile) return T("nvOff");
        string fingerprint = NvFingerprint(prefs.library);
        var read = demo ? null : nvRead;
        string verdict = read == null ? null : read.Verdict(NvProfile.Recommended);
        if (verdict == "elsewhere") return T("nvElsewhere",read.Holder);
        if (verdict != null && verdict != "ok") return T("nvMissing");
        if (!demo && prefs.nvProfileApplied != fingerprint) return T(prefs.nvProfileApplied == "declined:" + fingerprint ? "nvDeclined" : "nvPending");
        fine = true;
        return T("nvProfileHint",Listed(NvProfile.Recommended.Select(s => T("nvset_" + s.Key.Replace('-','_'),(s.Key == "shader-heap" ? s.Value >> 30 : s.Value / 1024).ToString()))));
    }
}
}
