// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed class TrueKeys {
    internal const string Key = "truekeys", Ours = "coroq";
    internal const string Loader = "amd_fidelityfx_loader_xbox.dll", GameLoader = "amd_fidelityfx_loader_xbox_original.dll", Status = "truekeys-status.txt";
    internal const string Entry = "truekeys_dll_main";
    const long Largest = 64L << 20;
    const string Number = @" ([0-9][0-9A-Za-z.+-]{0,23})(?![0-9A-Za-z.+-])";
    static readonly Dictionary<string,KeyValuePair<string,string>> known = new Dictionary<string,KeyValuePair<string,string>>(Files.Names);
    internal static TrueKeys ForTests;
    internal string Version;
    internal bool LoaderKept;

    internal static TrueKeys Beside(string image) {
        try { return String.IsNullOrEmpty(image) ? null : In(Path.GetDirectoryName(image)); }
        catch (ArgumentException) { return null; }
    }
    internal static TrueKeys In(string folder) {
        if (String.IsNullOrEmpty(folder)) return null;
        try {
            var dll = new FileInfo(Path.Combine(folder,Loader));
            string version = !dll.Exists || dll.Length > Largest ? null : VersionOf(dll);
            if (version == null) return null;
            return new TrueKeys { Version = version.Length > 0 ? version : Said(StatusOf(folder),"version"), LoaderKept = File.Exists(Path.Combine(folder,GameLoader)) };
        } catch (Exception e) { if (!Unreadable(e)) throw; return null; }
    }
    static bool Unreadable(Exception e) { return GameFolder.Expected(e) || e is System.Security.SecurityException; }
    static string VersionOf(FileInfo dll) {
        string state = dll.Length.ToString(CultureInfo.InvariantCulture) + "|" + dll.LastWriteTimeUtc.Ticks.ToString(CultureInfo.InvariantCulture);
        lock (known) {
            KeyValuePair<string,string> before;
            if (known.TryGetValue(dll.FullName,out before) && before.Key == state) return before.Value;
            string version = null;
            if (Mods.KindOf(dll.FullName,name => name == Entry) == DllKind.Hook)
                version = Regex.Match(Encoding.GetEncoding(28591).GetString(File.ReadAllBytes(dll.FullName)),"truekeys-runtime" + Number,RegexOptions.CultureInvariant).Groups[1].Value;
            known[dll.FullName] = new KeyValuePair<string,string>(state,version);
            return version;
        }
    }
    static string StatusOf(string folder) {
        var file = new FileInfo(Path.Combine(folder,Status));
        return file.Exists && file.Length <= Largest ? File.ReadAllText(file.FullName) : "";
    }
    static string Said(string status,string name) {
        var line = Regex.Match(status,"^" + name + Number,RegexOptions.CultureInvariant | RegexOptions.Multiline);
        return line.Success ? line.Groups[1].Value : null;
    }
    internal static string Face(TrueKeys its) { return its == null ? "" : its.Version + "|" + its.LoaderKept; }
    internal static string Forced(string variable) {
        string v = (variable ?? "").Trim().ToLowerInvariant();
        return v.Length == 0 ? null : new[]{"0","off","false",Ours}.Contains(v) ? Ours : Key;
    }
    internal static string Report(string image) {
        var its = Beside(image);
        if (its == null) return "not installed";
        string said = "version " + (its.Version ?? "unknown") + ", the game's own loader " + (its.LoaderKept ? "kept" : "missing");
        try {
            string folder = Path.GetDirectoryName(image), status = StatusOf(folder);
            return said + (status.Length == 0 ? ", never started" : ", last status " + WindowsEvents.Iso(File.GetLastWriteTimeUtc(Path.Combine(folder,Status)))
                + ", settings read " + (Said(status,"loads") ?? "unknown") + ", problems " + (Said(status,"problems") ?? "unknown"));
        } catch (Exception e) { if (!Unreadable(e)) throw; return said + ", status not read"; }
    }
}

internal sealed partial class Shell {
    static readonly string[] KeyedParts = {"keys.","mouse.","on_foot.","steering."}, KeyedRows = {"pad.ignore_kbm","prompts.style","mouse_raw_reclaim","vehicle_right_click"};
    string trueKeysDrawn;
    TrueKeys TrueKeysOf(GameEntry g) { return TrueKeys.ForTests ?? (demo || g == null ? null : TrueKeys.Beside(g.path)); }
    string WithTrueKeys(string id) {
        if (id == "keys.files") return null;
        if (id == "pad.bumper_yaw") return M("menu.sw.truekeys.aside");
        return KeyedRows.Contains(id) || KeyedParts.Any(part => id.StartsWith(part,StringComparison.Ordinal)) ? M("menu.sw.truekeys.has_it") : null;
    }
    void LookForTrueKeys() {
        if (OnModsTab && !working && !RestingInGame && pageHeld == 0 && TrueKeys.Face(TrueKeysOf(current)) != trueKeysDrawn) DrawAgain(null);
    }
    void TrueKeysPane(Panel body,GameEntry g) {
        var its = TrueKeysOf(g);
        trueKeysDrawn = TrueKeys.Face(its);
        var pane = Pane(body,ProductNames.KeysTool,PaneLink(T("truekeysPage"),delegate { Open(ProductNames.KeysToolPage); },"external-link"));
        var state = Words(Tied(its == null ? T("truekeysNone") : its.Version == null ? T("truekeysHere") : T("truekeysVersion",its.Version)),13,18,P("Muted"),400,true);
        state.Margin = new Thickness(0,-9,0,0);
        pane.Children.Add(state);
        if (its == null) return;
        if (!its.LoaderKept) {
            var gone = Words(T("gameFilesMissing",TrueKeys.GameLoader) + "\n" + T("truekeysLoader"),13,18,P("Amber"),400,true); gone.Margin = new Thickness(0,8,0,0);
            pane.Children.Add(gone);
        }
        var row = MakeRow(TrueKeys.Key,RowsFor(g));
        if (row == null) return;
        var list = new StackPanel { Margin = new Thickness(-16,8,-10,-8) };
        Entry(list,row.Label,Dropdown(row.Label,row.Labels,row.At,i => {
            var settings = GraphicsFor(g);
            settings.SetSwitch(TrueKeys.Key,SwitchKeys.Find(TrueKeys.Key).Words[i]);
            SaveFor(g,settings);
        },ControlColumn,row.Free),row.Lock ?? row.Help);
        pane.Children.Add(list);
    }
}
}
