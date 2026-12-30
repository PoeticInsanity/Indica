// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Windows;

namespace Coroq {
internal enum RowKind { Switch, Step, Segment, Drop, Slide, Act, Say, Own }

internal sealed class SettingRow {
    internal const string Live = "live", Pause = "pause", Next = "next";
    internal readonly string Id;
    internal string Label, Name, Help, When, Flag, Lock, Warn, FixLabel, OrLabel, Mark, Other, FactsName, HiddenBy;
    internal RowKind Kind;
    internal string[] Labels = new string[0], Off, Beside;
    internal int At = -1, Rest = -1, Below, Above;
    internal int[] Lit;
    internal bool Levels, Held, Waits, Set, Idle, Apart;
    internal Action<int> Pick;
    internal Action Act, Clear, Fix, Or;
    internal Func<FrameworkElement> Own;
    internal readonly List<string> Notes = new List<string>();
    internal readonly List<string[]> Facts = new List<string[]>();

    internal SettingRow(string id,string label,string help,string when) { Id = id; Label = label; Help = help; When = when; }

    internal string Value { get { return At >= 0 && At < Labels.Length ? Labels[At] : Other ?? ""; } }
    internal bool Free { get { return !Held && Lock == null; } }
    internal bool Changed { get { return Set || Rest >= 0 && At != Rest; } }
    internal bool Asks { get { return Warn != null || FixLabel != null && Lock != null; } }
    internal bool Resets { get { return (Free || Apart && !Held) && Changed && (Clear != null || Rest >= 0 && Pick != null); } }
    internal void Reset() { if (Clear != null) Clear(); else Pick(Rest); }

    SettingRow Hold(RowKind kind,string[] labels,int at,Action<int> pick,int rest) {
        Kind = kind; Labels = labels; At = at < labels.Length ? at : -1; Pick = pick; Rest = rest;
        return this;
    }
    internal SettingRow Turn(string off,string on,bool? now,Action<bool> turn,bool? rest = null) {
        return Hold(RowKind.Switch,new[]{off,on},now == null ? -1 : now.Value ? 1 : 0,i => turn(i == 1),rest == null ? -1 : rest.Value ? 1 : 0);
    }
    internal SettingRow Steps(string[] labels,int at,Action<int> pick,int rest = -1) {
        Levels = labels.Length > 2;
        return Hold(RowKind.Step,labels,at,pick,rest);
    }
    internal SettingRow Turns(string[] labels,int at,Action<int> pick,int rest = -1) { return Hold(RowKind.Step,labels,at,pick,rest); }
    internal SettingRow Segments(string[] labels,int at,Action<int> pick,int rest = -1) { return Hold(RowKind.Segment,labels,at,pick,rest); }
    internal SettingRow Drops(string[] labels,int at,Action<int> pick,int rest = -1) { return Hold(RowKind.Drop,labels,at,pick,rest); }
    internal static bool Lists { get { return Product.Enabled("COROQ_LAUNCHER_LISTS"); } }
    internal SettingRow Named(string[] labels,int at,Action<int> pick,int rest = -1) { return Lists ? Drops(labels,at,pick,rest) : Turns(labels,at,pick,rest); }
    internal SettingRow Slides(string[] labels,int at,Action<int> pick,int rest = -1) { return Hold(RowKind.Slide,labels,at,pick,rest); }
    internal SettingRow Says(string value) { Kind = RowKind.Say; Other = value ?? ""; return this; }
    internal SettingRow Acts(string caption,Action act) { Kind = RowKind.Act; Other = caption; Act = act; return this; }
    internal SettingRow Draws(string mark,Func<FrameworkElement> own) { Kind = RowKind.Own; Mark = mark; Own = own; return this; }

    internal SettingRow Locked(string why) { if (Lock == null && !String.IsNullOrWhiteSpace(why)) Lock = why; return this; }
    internal SettingRow Warns(string text) {
        if (!String.IsNullOrWhiteSpace(text)) Warn = Warn == null ? text : Warn + "\n" + text;
        return this;
    }
    internal SettingRow Note(string text) { if (!String.IsNullOrWhiteSpace(text) && !Notes.Contains(text)) Notes.Add(text); return this; }
    internal SettingRow Fact(string name,string value,bool now = false) { Facts.Add(new[]{name,value,now ? "now" : null}); return this; }
    internal SettingRow Fixes(string label,Action fix,string orLabel = null,Action or = null) { FixLabel = label; Fix = fix; OrLabel = orLabel; Or = or; return this; }
    internal SettingRow Without(string[] off,bool idle = false) { Off = off != null && off.Any(o => !String.IsNullOrEmpty(o)) ? off : null; Idle = idle; return this; }
    internal SettingRow Sized(string[] beside) { Beside = beside; return this; }
    internal SettingRow Else(string other) { Other = other; return this; }
    internal SettingRow First(params string[] words) {
        var order = words.Select(w => Array.IndexOf(Labels,w)).Where(i => i >= 0).Union(Enumerable.Range(0,Labels.Length)).ToArray();
        if (Kind == RowKind.Switch || order.SequenceEqual(Enumerable.Range(0,Labels.Length))) return this;
        var pick = Pick;
        if (Off != null) Off = order.Select(i => i < Off.Length ? Off[i] : null).ToArray();
        if (Beside != null) Beside = order.Select(i => i < Beside.Length ? Beside[i] : null).ToArray();
        Labels = order.Select(i => Labels[i]).ToArray(); At = Array.IndexOf(order,At); Rest = Array.IndexOf(order,Rest);
        Pick = i => pick(order[i]);
        return this;
    }

    internal string Face {
        get {
            return String.Join("\n",new[]{Kind.ToString(),Label,Flag,Mark,Other,String.Join("\t",Labels),Off == null ? "" : String.Join("\t",Off),Beside == null ? "" : String.Join("\t",Beside),
                At.ToString(CultureInfo.InvariantCulture),Below + "-" + Above,Levels ? "l" : "",Lit == null ? "" : String.Join(",",Lit),Free ? "f" : "",Idle ? "i" : "",Waits ? When : "",Asks ? "!" : ""});
        }
    }
}
}
